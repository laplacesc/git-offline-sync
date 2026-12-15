//! 活动记录：每个修改操作的命令、退出码、耗时、结果与业务摘要。
//! 原始输出只经事件推送，不写盘。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::error::{invalid, Result, SyncError};
use super::extranet::dev_repo::DevRepoStatus;
use super::extranet::return_export::ReturnExport;
use super::extranet::workspace::{HarvestOutcome, WorkspaceStatus};
use super::git::{redact, LogEvent, LogKind};
use super::intranet::export::{ExportOutcome, MirrorStatus};
use super::intranet::intake::IntakeOutcome;
use super::intranet::push::{PushOutcome, PushPlan};
use super::package::Kind;
use super::store;

/// 每个项目保留的记录数。
pub const LIMIT: usize = 500;
const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Ok,
    Failed,
    Cancelled,
    /// 推送后无法确认远程值等于源提交。
    Unconfirmed,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommandRecord {
    /// 已脱敏的命令行。
    pub text: String,
    /// 超时、取消或无法启动时为空。
    pub code: Option<i32>,
    /// 命令未结束时为空。
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

/// 业务结果：列表中显示 `summary`，详情中显示 `facts`。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
pub struct ActivityDetail {
    pub summary: String,
    pub facts: Vec<Fact>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivityRecord {
    pub id: String,
    pub label: String,
    /// 开始时间（毫秒时间戳）。
    pub started_at: u64,
    pub duration_ms: u32,
    pub outcome: Outcome,
    pub error: Option<String>,
    pub commands: Vec<CommandRecord>,
    pub detail: Option<ActivityDetail>,
}

#[derive(Serialize, Deserialize)]
struct ActivityFile {
    version: u32,
    records: Vec<ActivityRecord>,
}

fn fact(label: &str, value: impl Into<String>) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
    }
}

fn short(oid: &str) -> String {
    oid.chars().take(8).collect()
}

pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Full => "全量",
        Kind::Incr => "增量",
        Kind::Back => "回传",
    }
}

fn warnings(facts: &mut Vec<Fact>, list: &[String]) {
    if !list.is_empty() {
        facts.push(fact("警告", list.join("\n")));
    }
}

/// 操作返回值的业务摘要。没有业务结果的类型使用默认实现。
pub trait Summarize {
    fn detail(&self) -> Option<ActivityDetail> {
        None
    }

    /// 结果已核实；为 `false` 时操作记为“推送未确认”。
    fn confirmed(&self) -> bool {
        true
    }
}

impl Summarize for () {}
impl Summarize for String {}
impl Summarize for Vec<String> {}
impl Summarize for MirrorStatus {}
impl Summarize for DevRepoStatus {}
impl Summarize for PushPlan {}
impl Summarize for WorkspaceStatus {}

impl Summarize for ExportOutcome {
    fn detail(&self) -> Option<ActivityDetail> {
        Some(match self {
            ExportOutcome::NothingToSync => ActivityDetail {
                summary: "无需同步".into(),
                facts: vec![],
            },
            ExportOutcome::Exported {
                file,
                kind,
                seq,
                branches,
                tags,
                new_series,
                warnings: list,
                ..
            } => {
                let mut facts = vec![fact("文件", file)];
                if *new_series {
                    facts.push(fact("序号组", "开始新的序号组"));
                }
                warnings(&mut facts, list);
                ActivityDetail {
                    summary: format!(
                        "#{seq} · {} · {branches} 分支 {tags} 标签",
                        kind_label(*kind)
                    ),
                    facts,
                }
            }
        })
    }
}

impl Summarize for IntakeOutcome {
    fn detail(&self) -> Option<ActivityDetail> {
        let r = &self.receipt;
        let mut facts = vec![
            fact("文件", &r.file),
            fact(
                "分支",
                r.items
                    .iter()
                    .map(|i| i.source.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
        ];
        warnings(&mut facts, &self.warnings);
        Some(ActivityDetail {
            summary: if self.already {
                format!("#{} · 已接收过", r.seq)
            } else {
                format!("#{} · {} 个分支", r.seq, r.items.len())
            },
            facts,
        })
    }
}

impl Summarize for PushOutcome {
    fn detail(&self) -> Option<ActivityDetail> {
        Some(match self {
            PushOutcome::Pushed {
                target,
                branch,
                from,
                to,
                commits,
            } => ActivityDetail {
                summary: format!(
                    "{branch} · {} → {} · {commits} 提交",
                    from.as_deref().map_or("新分支".into(), short),
                    short(to)
                ),
                facts: vec![
                    fact("分支", branch),
                    fact("目标", target),
                    fact("推送前", from.as_deref().unwrap_or("（无）")),
                    fact("推送后", to),
                    fact("提交", commits.to_string()),
                ],
            },
            PushOutcome::Unknown {
                branch,
                remote_oid,
                detail,
            } => ActivityDetail {
                summary: format!("{branch} · 未确认"),
                facts: vec![
                    fact("分支", branch),
                    fact("远程当前值", remote_oid.as_deref().unwrap_or("无法读取")),
                    fact("原因", detail),
                ],
            },
        })
    }

    fn confirmed(&self) -> bool {
        matches!(self, PushOutcome::Pushed { .. })
    }
}

impl Summarize for ReturnExport {
    fn detail(&self) -> Option<ActivityDetail> {
        let mut facts = vec![
            fact("文件", &self.file),
            fact("分支", self.branches.join("\n")),
        ];
        warnings(&mut facts, &self.warnings);
        Some(ActivityDetail {
            summary: format!(
                "#{} · {} 分支 · {} 提交",
                self.seq,
                self.branches.len(),
                self.commits
            ),
            facts,
        })
    }
}

impl Summarize for HarvestOutcome {
    fn detail(&self) -> Option<ActivityDetail> {
        let mut facts = vec![
            fact("分支", &self.branch),
            fact("收回前", self.old.as_deref().unwrap_or("（无）")),
            fact("收回后", &self.new),
            fact("提交", self.commits.to_string()),
        ];
        if self.uncommitted > 0 {
            facts.push(fact("未收回的修改", format!("{} 个文件", self.uncommitted)));
        }
        Some(ActivityDetail {
            summary: format!("{} · {} 提交", self.branch, self.commits),
            facts,
        })
    }
}

/// 包裹操作的 logger：标注操作与命令序号，并收集命令摘要。
pub struct Recorder {
    op: u32,
    started_at: u64,
    started: Instant,
    commands: Mutex<Vec<CommandRecord>>,
}

impl Recorder {
    pub fn new(op: u32) -> Self {
        Self {
            op,
            started_at: super::git::now_ms(),
            started: Instant::now(),
            commands: Mutex::default(),
        }
    }

    pub fn observe(&self, e: &mut LogEvent) {
        let mut commands = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        e.op = Some(self.op);
        match e.kind {
            LogKind::Cmd => commands.push(CommandRecord {
                text: e.text.clone(),
                code: None,
                duration_ms: None,
            }),
            LogKind::Exit => {
                if let Some(last) = commands.last_mut() {
                    last.code = e.code;
                    last.duration_ms = e.duration_ms;
                }
            }
            _ => {}
        }
        // 命令结束后的信息与错误属于操作本身。
        let running = commands.last().is_some_and(|c| c.duration_ms.is_none());
        if matches!(e.kind, LogKind::Cmd | LogKind::Exit) || running {
            e.cmd = commands.len().checked_sub(1).map(|i| i as u32);
        }
    }

    pub fn finish<T: Summarize>(&self, label: &str, result: &Result<T>) -> ActivityRecord {
        let (outcome, error, detail) = match result {
            Ok(v) if v.confirmed() => (Outcome::Ok, None, v.detail()),
            Ok(v) => (Outcome::Unconfirmed, None, v.detail()),
            Err(SyncError::Cancelled) => (Outcome::Cancelled, None, None),
            Err(e) => (Outcome::Failed, Some(redact(&e.to_string())), None),
        };
        ActivityRecord {
            id: uuid::Uuid::new_v4().to_string(),
            label: label.into(),
            started_at: self.started_at,
            duration_ms: u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX),
            outcome,
            error,
            commands: self
                .commands
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            detail,
        }
    }
}

/// 项目标识只用作文件名：限定为 UUID 字符集。
fn path(dir: &Path, project_id: &str) -> Result<PathBuf> {
    if project_id.is_empty()
        || !project_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return invalid("项目标识无效");
    }
    Ok(dir.join("activity").join(format!("{project_id}.json")))
}

fn read(path: &Path) -> Result<Vec<ActivityRecord>> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    serde_json::from_slice::<ActivityFile>(&bytes)
        .map(|f| f.records)
        .map_err(|e| SyncError::Invalid(format!("活动记录损坏：{}：{e}", path.display())))
}

/// 最新的在前。
pub fn list(dir: &Path, project_id: &str) -> Result<Vec<ActivityRecord>> {
    read(&path(dir, project_id)?)
}

/// 追加一条记录；损坏的文件改名保留后重新开始，不阻塞后续操作。
pub fn append(dir: &Path, project_id: &str, record: ActivityRecord) -> Result<()> {
    let path = path(dir, project_id)?;
    let mut records = match read(&path) {
        Ok(r) => r,
        Err(SyncError::Invalid(_)) => {
            let mut aside = path.clone().into_os_string();
            aside.push(format!(".corrupt-{}", super::package::now_secs()));
            fs::rename(&path, aside)?;
            vec![]
        }
        Err(e) => return Err(e),
    };
    records.insert(0, record);
    records.truncate(LIMIT);
    store::write_json(
        &path,
        &ActivityFile {
            version: VERSION,
            records,
        },
    )
}

/// 删除项目的活动记录及其备份。
pub fn remove(dir: &Path, project_id: &str) -> Result<()> {
    let path = path(dir, project_id)?;
    let mut backup = path.clone().into_os_string();
    backup.push(".bak");
    for p in [path, PathBuf::from(backup)] {
        match fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(label: &str) -> ActivityRecord {
        Recorder::new(1).finish::<()>(label, &Ok(()))
    }

    #[test]
    fn appends_newest_first_and_keeps_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..=LIMIT {
            append(dir.path(), "p1", record(&i.to_string())).unwrap();
        }
        let list = list(dir.path(), "p1").unwrap();
        assert_eq!(list.len(), LIMIT);
        assert_eq!(list[0].label, LIMIT.to_string());
        assert_eq!(list[LIMIT - 1].label, "1", "oldest record dropped");
    }

    #[test]
    fn corrupt_file_is_reported_on_read_and_set_aside_on_write() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("activity").join("p1.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "{not json").unwrap();
        let err = list(dir.path(), "p1").unwrap_err().to_string();
        assert!(err.contains(&file.display().to_string()), "{err}");

        append(dir.path(), "p1", record("next")).unwrap();
        assert_eq!(list(dir.path(), "p1").unwrap().len(), 1);
        let aside = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("p1.json.corrupt-")
            });
        assert!(aside, "corrupt file kept for inspection");
    }

    #[test]
    fn remove_deletes_records_and_rejects_path_like_ids() {
        let dir = tempfile::tempdir().unwrap();
        append(dir.path(), "p1", record("a")).unwrap();
        append(dir.path(), "p1", record("b")).unwrap();
        remove(dir.path(), "p1").unwrap();
        assert!(!dir.path().join("activity/p1.json").exists());
        assert!(!dir.path().join("activity/p1.json.bak").exists());
        assert!(list(dir.path(), "../x").is_err());
    }

    #[test]
    fn recorder_numbers_commands_and_maps_outcomes() {
        let rec = Recorder::new(7);
        let mut events = Vec::new();
        for (kind, code) in [
            (LogKind::Cmd, None),
            (LogKind::Stdout, None),
            (LogKind::Exit, Some(0)),
            (LogKind::Info, None),
            (LogKind::Cmd, None),
            (LogKind::Exit, Some(128)),
        ] {
            let mut e = LogEvent {
                kind,
                text: "x".into(),
                ts: 0,
                op: None,
                cmd: None,
                code,
                duration_ms: (kind == LogKind::Exit).then_some(5),
            };
            rec.observe(&mut e);
            events.push((e.op, e.cmd));
        }
        assert_eq!(
            events,
            [
                (Some(7), Some(0)),
                (Some(7), Some(0)),
                (Some(7), Some(0)),
                (Some(7), None),
                (Some(7), Some(1)),
                (Some(7), Some(1)),
            ]
        );
        let failed = rec.finish::<()>(
            "导出更新包",
            &Err(SyncError::Invalid("https://oauth2:abc123@h/x.git".into())),
        );
        assert_eq!(failed.outcome, Outcome::Failed);
        assert_eq!(failed.commands.len(), 2);
        assert_eq!(failed.commands[1].code, Some(128));
        assert!(!failed.error.unwrap().contains("abc123"));
        assert_eq!(
            rec.finish::<()>("x", &Err(SyncError::Cancelled)).outcome,
            Outcome::Cancelled
        );
    }

    #[test]
    fn summaries_cover_nothing_to_sync_dev_sync_failure_and_unconfirmed_push() {
        assert_eq!(
            ExportOutcome::NothingToSync.detail().unwrap().summary,
            "无需同步"
        );
        let exported = ExportOutcome::Exported {
            file: "core-incr-14.bundle".into(),
            kind: Kind::Incr,
            seq: 14,
            series: "s".into(),
            branches: 3,
            tags: 2,
            new_series: false,
            warnings: vec![],
        };
        assert_eq!(
            exported.detail().unwrap().summary,
            "#14 · 增量 · 3 分支 2 标签"
        );

        let unknown = PushOutcome::Unknown {
            branch: "main".into(),
            remote_oid: None,
            detail: "timeout".into(),
        };
        let rec = Recorder::new(1).finish("推送到 GitLab", &Ok(unknown));
        assert_eq!(rec.outcome, Outcome::Unconfirmed);
        let facts = rec.detail.unwrap().facts;
        assert!(facts
            .iter()
            .any(|f| f.label == "远程当前值" && f.value == "无法读取"));
    }
}
