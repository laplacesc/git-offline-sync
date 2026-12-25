//! 应用更新命令：检查、下载、安装并重启。

use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event;

use super::{internal, lock, state, CmdResult};
use crate::core::error::{AppError, SyncError};
use crate::core::update;

#[derive(Debug, Clone, Serialize, Type)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
}

/// 下载进度，0–100。
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct UpdateProgress(pub u8);

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, SyncError> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| internal(format!("后台任务失败：{e}")))?
        .map_err(AppError::from)
}

/// 自动检查最多等 8 秒，手动检查最多等 15 秒。
#[tauri::command]
#[specta::specta]
pub async fn check_update(app: AppHandle, manual: bool) -> CmdResult<Option<UpdateInfo>> {
    let timeout = Duration::from_secs(if manual { 15 } else { 8 });
    let release = blocking(move || update::check(timeout)).await?;
    let info = release.as_ref().map(|r| UpdateInfo {
        version: r.version.clone(),
        notes: r.notes.clone(),
    });
    *lock(&state(&app).release) = release;
    Ok(info)
}

#[tauri::command]
#[specta::specta]
pub async fn download_update(app: AppHandle) -> CmdResult<()> {
    let release = lock(&state(&app).release)
        .clone()
        .ok_or_else(|| internal("请先检查更新"))?;
    let emitter = app.clone();
    let file = blocking(move || {
        update::download(&release, |percent| {
            let _ = UpdateProgress(percent).emit(&emitter);
        })
    })
    .await?;
    *lock(&state(&app).update_file) = Some(file);
    Ok(())
}

/// 启动安装并退出应用，装完自动重启；有变更操作运行时拒绝。
#[tauri::command]
#[specta::specta]
pub async fn install_update(app: AppHandle) -> CmdResult<()> {
    let _guard = state(&app).operations.start()?;
    let file = lock(&state(&app).update_file)
        .clone()
        .ok_or_else(|| internal("更新尚未下载"))?;
    let identifier = app.config().identifier.clone();
    blocking(move || update::install(&file, &identifier)).await?;
    app.exit(0);
    Ok(())
}
