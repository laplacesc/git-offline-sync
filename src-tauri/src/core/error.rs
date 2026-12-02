use serde::Serialize;
use specta::Type;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("找不到或无法执行 git：{0}")]
    GitNotFound(String),
    #[error("git 命令失败（退出码 {code}）：{cmd}\n{stderr}")]
    Git {
        cmd: String,
        code: i32,
        stderr: String,
    },
    #[error("{0}")]
    Invalid(String),
    /// 目标状态与操作前提冲突（分叉、占用、已存在）。
    #[error("{0}")]
    Conflict(String),
    /// 界面展示的数据已过期，需要刷新后重试。
    #[error("{0}")]
    Stale(String),
    #[error("另一个操作尚未结束，请稍后重试")]
    Busy,
    #[error("操作已取消")]
    Cancelled,
    #[error("Git 操作超过 {0} 秒，已停止。请检查网络和仓库状态后重试。")]
    TimedOut(u64),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = SyncError> = std::result::Result<T, E>;

pub fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(SyncError::Invalid(message.into()))
}

pub fn conflict<T>(message: impl Into<String>) -> Result<T> {
    Err(SyncError::Conflict(message.into()))
}

pub fn stale<T>(message: impl Into<String>) -> Result<T> {
    Err(SyncError::Stale(message.into()))
}

#[derive(Debug, Clone, Copy, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Invalid,
    Conflict,
    Stale,
    Cancelled,
    TimedOut,
    Busy,
    Git,
    Io,
}

/// IPC 层统一错误：前端按 `kind` 决定展示方式。
#[derive(Debug, Clone, Serialize, Type)]
pub struct AppError {
    pub kind: ErrorKind,
    pub message: String,
    pub detail: Option<String>,
}

impl From<SyncError> for AppError {
    fn from(error: SyncError) -> Self {
        let kind = match &error {
            SyncError::GitNotFound(_) | SyncError::Git { .. } => ErrorKind::Git,
            SyncError::Invalid(_) | SyncError::Json(_) => ErrorKind::Invalid,
            SyncError::Conflict(_) => ErrorKind::Conflict,
            SyncError::Stale(_) => ErrorKind::Stale,
            SyncError::Busy => ErrorKind::Busy,
            SyncError::Cancelled => ErrorKind::Cancelled,
            SyncError::TimedOut(_) => ErrorKind::TimedOut,
            SyncError::Io(_) => ErrorKind::Io,
        };
        let (message, detail) = match &error {
            SyncError::Git { cmd, code, stderr } => (
                format!("Git 命令失败（退出码 {code}）"),
                Some(format!("{cmd}\n{stderr}")),
            ),
            other => (other.to_string(), None),
        };
        AppError {
            kind,
            message: super::git::redact(&message),
            detail: detail.map(|d| super::git::redact(&d)),
        }
    }
}
