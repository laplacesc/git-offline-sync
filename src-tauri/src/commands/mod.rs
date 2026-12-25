//! Tauri 命令：把 core 暴露给前端。Git 调用是阻塞的，统一放到 blocking 线程执行；
//! 日志与操作状态通过类型化事件推送。

pub mod extranet;
pub mod intranet;
pub mod update;
pub mod workspace;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::core::activity::{self, Recorder, Summarize};
use crate::core::config::{
    self, AppConfig, ExtranetSide, IntranetSide, LoadedConfig, Project, Side,
};
use crate::core::error::{AppError, ErrorKind, SyncError};
use crate::core::extranet::workspace as ws;
use crate::core::git::{Git, LogEvent, LogKind, OperationGuard, OperationRegistry};
use crate::core::ovnfs::{self, Ovnfs, OvnfsStatus};
use crate::core::paths;
use crate::core::terminal::{self, TerminalOptions};

pub const MIN_GIT: (u32, u32) = (2, 36);

pub type CmdResult<T> = Result<T, AppError>;

/// Git 命令与输出日志。
#[derive(Debug, Clone, Serialize, Type, Event)]
pub struct GitLog(pub LogEvent);

/// 应用内正在进行的变更操作；`None` 表示空闲。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct OperationChanged {
    pub id: Option<u32>,
    pub label: Option<String>,
    /// 操作结束时的活动记录；开始与查询时为空。
    pub finished: Option<Finished>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    pub project_id: String,
    pub record_id: String,
    pub outcome: activity::Outcome,
}

pub struct AppState {
    config_dir: PathBuf,
    config: Mutex<AppConfig>,
    operations: OperationRegistry,
    label: Mutex<Option<String>>,
    ovnfs: Mutex<Option<(OvnfsStatus, Option<Ovnfs>)>>,
    /// 最近一次检查发现的新版本，以及已下载并校验的更新文件。
    release: Mutex<Option<crate::core::update::Release>>,
    update_file: Mutex<Option<PathBuf>>,
}

impl AppState {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            config: Mutex::default(),
            operations: OperationRegistry::default(),
            label: Mutex::default(),
            ovnfs: Mutex::default(),
            release: Mutex::default(),
            update_file: Mutex::default(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn internal(message: impl Into<String>) -> AppError {
    AppError {
        kind: ErrorKind::Io,
        message: message.into(),
        detail: None,
    }
}

fn state(app: &AppHandle) -> tauri::State<'_, AppState> {
    app.state::<AppState>()
}

fn git_path(app: &AppHandle) -> Option<String> {
    lock(&state(app).config).git_path.clone()
}

/// 当前配置中的项目快照。
pub fn project(app: &AppHandle, id: &str) -> CmdResult<Project> {
    Ok(config::project(&lock(&state(app).config), id)?.clone())
}

pub fn intranet_side(p: &Project) -> CmdResult<&IntranetSide> {
    match &p.side {
        Side::Intranet(s) => Ok(s),
        Side::Extranet(_) => Err(SyncError::Invalid("该项目是外网项目".into()).into()),
    }
}

pub fn extranet_side(p: &Project) -> CmdResult<&ExtranetSide> {
    match &p.side {
        Side::Extranet(s) => Ok(s),
        Side::Intranet(_) => Err(SyncError::Invalid("该项目是内网项目".into()).into()),
    }
}

/// 传输目录中的文件；只接受文件名，防止越出目录。
pub fn transfer_file(p: &Project, file: &str) -> CmdResult<PathBuf> {
    let name = Path::new(file);
    if file.is_empty() || name.file_name().and_then(|n| n.to_str()) != Some(file) {
        return Err(SyncError::Invalid("包文件名无效".into()).into());
    }
    Ok(Path::new(&p.transfer_dir).join(file))
}

/// 缓存的 ovnfs 检测结果；`refresh` 时重新检测。
pub fn ovnfs(app: &AppHandle, refresh: bool) -> (OvnfsStatus, Option<Ovnfs>) {
    let st = state(app);
    let mut cached = lock(&st.ovnfs);
    if refresh || cached.is_none() {
        let configured = lock(&st.config).ovnfs_path.clone();
        *cached = Some(ovnfs::detect(configured.as_deref()));
    }
    cached.clone().expect("ovnfs detected")
}

fn emit_operation(
    app: &AppHandle,
    id: Option<u64>,
    label: Option<String>,
    finished: Option<Finished>,
) {
    let _ = OperationChanged {
        id: id.map(|i| i as u32),
        label,
        finished,
    }
    .emit(app);
}

/// 变更操作的活动记录目标：项目、标签与操作序号。
struct Journal<T> {
    dir: PathBuf,
    project_id: String,
    label: String,
    recorder: Arc<Recorder>,
    finish: fn(&Recorder, &str, &Result<T, SyncError>) -> activity::ActivityRecord,
}

async fn execute<T, F>(
    app: AppHandle,
    operation: Option<OperationGuard>,
    journal: Option<Journal<T>>,
    f: F,
) -> (CmdResult<T>, Option<Finished>)
where
    T: Send + 'static,
    F: FnOnce(&Git) -> Result<T, SyncError> + Send + 'static,
{
    let bin = git_path(&app);
    let emitter = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let recorder = journal.as_ref().map(|j| j.recorder.clone());
        let logger = move |mut e: LogEvent| {
            if let Some(r) = &recorder {
                r.observe(&mut e);
            }
            let _ = GitLog(e).emit(&emitter);
        };
        let mut git = Git::new(bin.as_deref(), &logger);
        if let Some(guard) = &operation {
            git = git.with_control(guard.control.clone());
        }
        let result = f(&git);
        if let Err(e) = &result {
            git.emit(LogKind::Error, e.to_string());
        }
        // 记录失败不影响操作结果，只留在日志里。
        let finished = journal.as_ref().and_then(|j| {
            let record = (j.finish)(&j.recorder, &j.label, &result);
            let finished = Finished {
                project_id: j.project_id.clone(),
                record_id: record.id.clone(),
                outcome: record.outcome,
            };
            match activity::append(&j.dir, &j.project_id, record) {
                Ok(()) => Some(finished),
                Err(e) => {
                    git.emit(LogKind::Error, format!("写入活动记录失败：{e}"));
                    None
                }
            }
        });
        drop(operation);
        (result.map_err(AppError::from), finished)
    })
    .await;
    result.unwrap_or_else(|e| (Err(internal(format!("后台任务失败：{e}"))), None))
}

/// 只读查询：不占用操作槽。
pub async fn query<T, F>(app: AppHandle, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Git) -> Result<T, SyncError> + Send + 'static,
{
    execute(app, None, None, f).await.0
}

/// 变更操作：应用内同一时间只允许一个。
pub async fn mutate<T, F>(app: AppHandle, project_id: &str, label: &str, f: F) -> CmdResult<T>
where
    T: Summarize + Send + 'static,
    F: FnOnce(&Git) -> Result<T, SyncError> + Send + 'static,
{
    let guard = state(&app).operations.start()?;
    let id = state(&app).operations.active_id();
    *lock(&state(&app).label) = Some(label.to_string());
    emit_operation(&app, id, Some(label.to_string()), None);
    let journal = Journal {
        dir: state(&app).config_dir.clone(),
        project_id: project_id.to_string(),
        label: label.to_string(),
        recorder: Arc::new(Recorder::new(id.unwrap_or(0) as u32)),
        finish: Recorder::finish::<T>,
    };
    let (result, finished) = execute(app.clone(), Some(guard), Some(journal), f).await;
    *lock(&state(&app).label) = None;
    emit_operation(&app, None, None, finished);
    result
}

// ---------------- 配置与环境 ----------------

#[tauri::command]
#[specta::specta]
pub fn load_config(app: AppHandle) -> CmdResult<LoadedConfig> {
    let st = state(&app);
    let loaded = config::load(&st.config_dir)?;
    *lock(&st.config) = loaded.config.clone();
    Ok(loaded)
}

#[tauri::command]
#[specta::specta]
pub fn save_config(app: AppHandle, config: AppConfig) -> CmdResult<()> {
    let st = state(&app);
    config::save(&st.config_dir, &config)?;
    // 已删除项目的活动记录随项目一起清理。
    for gone in lock(&st.config)
        .projects
        .iter()
        .filter(|old| !config.projects.iter().any(|p| p.id == old.id))
    {
        activity::remove(&st.config_dir, &gone.id)?;
    }
    let ovnfs_changed = lock(&st.config).ovnfs_path != config.ovnfs_path;
    *lock(&st.config) = config;
    if ovnfs_changed {
        *lock(&st.ovnfs) = None;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub available: bool,
    pub version: Option<String>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub os: String,
    pub version: String,
    pub config_path: String,
    pub git: GitStatus,
    pub ovnfs: OvnfsStatus,
}

/// 检测 Git 与 ovnfs。
#[tauri::command]
#[specta::specta]
pub async fn environment(app: AppHandle) -> CmdResult<Environment> {
    let config_path = state(&app).config_dir.join(config::FILE);
    let git = query(app.clone(), |g| {
        Ok(match g.version() {
            Ok((major, minor, raw)) if (major, minor) >= MIN_GIT => GitStatus {
                available: true,
                version: Some(raw),
                problem: None,
            },
            Ok((_, _, raw)) => GitStatus {
                available: false,
                problem: Some(format!(
                    "Git 版本过低：{raw}，需要 ≥ {}.{}",
                    MIN_GIT.0, MIN_GIT.1
                )),
                version: Some(raw),
            },
            Err(e) => GitStatus {
                available: false,
                version: None,
                problem: Some(format!("未找到可用的 Git：{e}")),
            },
        })
    })
    .await?;
    let handle = app.clone();
    let ovnfs = tauri::async_runtime::spawn_blocking(move || ovnfs(&handle, true).0)
        .await
        .map_err(|e| internal(format!("后台任务失败：{e}")))?;
    Ok(Environment {
        os: std::env::consts::OS.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        config_path: config_path.display().to_string(),
        git,
        ovnfs,
    })
}

// ---------------- 操作 ----------------

#[tauri::command]
#[specta::specta]
pub fn active_operation(app: AppHandle) -> OperationChanged {
    let st = state(&app);
    let label = lock(&st.label).clone();
    OperationChanged {
        id: st.operations.active_id().map(|i| i as u32),
        label,
        finished: None,
    }
}

/// 项目的活动记录，最新的在前。
#[tauri::command]
#[specta::specta]
pub fn list_activity(
    app: AppHandle,
    project_id: String,
) -> CmdResult<Vec<activity::ActivityRecord>> {
    let p = project(&app, &project_id)?;
    Ok(activity::list(&state(&app).config_dir, &p.id)?)
}

/// 取消当前变更操作；原操作完成前仍占用执行槽。
#[tauri::command]
#[specta::specta]
pub fn cancel_operation(app: AppHandle, id: u32) -> bool {
    state(&app).operations.cancel(u64::from(id))
}

/// 校验路径属于项目：项目配置的目录，外网项目另含工作区目录（含外部 ovnfs checkout）。
async fn project_path(app: &AppHandle, project_id: &str, path: String) -> CmdResult<PathBuf> {
    let p = project(app, project_id)?;
    let handle = app.clone();
    query(app.clone(), move |g| {
        let mut roots = paths::project_roots(&p);
        if let Side::Extranet(s) = &p.side {
            let tool = ovnfs(&handle, false).1;
            roots.extend(ws::dirs(g, Path::new(&s.dev_repo), tool.as_ref())?);
        }
        paths::check(Path::new(&path), &roots)
    })
    .await
}

/// 在文件管理器中打开目录，或定位文件（`reveal`）。
#[tauri::command]
#[specta::specta]
pub async fn open_path(
    app: AppHandle,
    project_id: String,
    path: String,
    reveal: bool,
) -> CmdResult<()> {
    let real = project_path(&app, &project_id, path).await?;
    let opened = if reveal {
        tauri_plugin_opener::reveal_item_in_dir(&real)
    } else {
        tauri_plugin_opener::open_path(&real, None::<&str>)
    };
    opened.map_err(|e| internal(format!("无法在文件管理器中打开 {}：{e}", real.display())))
}

/// 在所选终端中打开目录。
#[tauri::command]
#[specta::specta]
pub async fn open_terminal(app: AppHandle, project_id: String, path: String) -> CmdResult<()> {
    let real = project_path(&app, &project_id, path).await?;
    if !real.is_dir() {
        return Err(SyncError::Invalid(format!("不是目录：{}", real.display())).into());
    }
    let choice = lock(&state(&app).config).terminal.clone();
    tauri::async_runtime::spawn_blocking(move || terminal::open(&choice, &real))
        .await
        .map_err(|e| internal(format!("后台任务失败：{e}")))?
        .map_err(AppError::from)
}

/// 终端选项：系统默认对应的终端与本平台预设的安装情况。
#[tauri::command]
#[specta::specta]
pub async fn terminal_options() -> CmdResult<TerminalOptions> {
    tauri::async_runtime::spawn_blocking(terminal::options)
        .await
        .map_err(|e| internal(format!("后台任务失败：{e}")))
}

pub fn builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            load_config,
            save_config,
            environment,
            active_operation,
            cancel_operation,
            list_activity,
            open_path,
            open_terminal,
            terminal_options,
            intranet::intranet_overview,
            intranet::create_mirror,
            intranet::fetch_mirror,
            intranet::export_package,
            intranet::intranet_returns,
            intranet::intake_return,
            intranet::fast_forward_return,
            intranet::cleanup_return,
            intranet::prepare_push,
            intranet::execute_push,
            intranet::discard_push,
            extranet::extranet_overview,
            extranet::preview_import,
            extranet::import_package,
            extranet::sync_dev_repo,
            extranet::return_branches,
            extranet::export_return,
            workspace::list_workspaces,
            workspace::branch_options,
            workspace::create_workspace,
            workspace::refresh_workspace,
            workspace::harvest_workspace,
            workspace::remove_workspace,
            update::check_update,
            update::download_update,
            update::install_update,
        ])
        .events(tauri_specta::collect_events![
            GitLog,
            OperationChanged,
            update::UpdateProgress
        ])
        .typ::<AppError>()
        .dangerously_cast_bigints_to_number()
}
