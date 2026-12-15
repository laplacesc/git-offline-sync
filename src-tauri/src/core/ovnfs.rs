//! ovnfs 命令行适配：检测、`new` / `ls` / `rm` 的 JSON 解析。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::core::error::{invalid, Result, SyncError};
use crate::core::git::{Git, LogKind};

/// 支持的最低版本。
const MIN_VERSION: (u32, u32, u32) = (0, 12, 0);

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OvnfsStatus {
    pub available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// 不可用原因。
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Checkout {
    pub name: String,
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub source: String,
    /// 源目录是 Git 仓库（checkout 内有独立的引用副本）。
    #[serde(default)]
    pub git: bool,
    #[serde(default)]
    pub dirty: bool,
}

#[derive(Deserialize)]
struct NewReply {
    checkout: Checkout,
}

#[derive(Deserialize)]
struct LsReply {
    #[serde(default)]
    checkouts: Vec<Checkout>,
}

/// 一个可用的 ovnfs 命令。
#[derive(Debug, Clone)]
pub struct Ovnfs {
    bin: PathBuf,
}

fn candidates(configured: Option<&str>) -> Vec<PathBuf> {
    if let Some(p) = configured.map(str::trim).filter(|p| !p.is_empty()) {
        return vec![PathBuf::from(p)];
    }
    let exe = if cfg!(windows) { "ovnfs.exe" } else { "ovnfs" };
    let mut out: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).map(|d| d.join(exe)).collect())
        .unwrap_or_default();
    // 图形界面启动的应用不读取 shell 配置，补上常见安装位置。
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        out.push(home.join(".local/bin").join(exe));
        out.push(
            home.join("Library/Application Support/Tern/ovnfs/bin")
                .join(exe),
        );
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("Tern/ovnfs/bin").join(exe));
    }
    out.push(PathBuf::from("/opt/homebrew/bin").join(exe));
    out.push(PathBuf::from("/usr/local/bin").join(exe));
    out
}

pub fn parse_version(raw: &str) -> Option<(u32, u32, u32)> {
    let v = raw.split_whitespace().find_map(|w| {
        w.strip_prefix('v')
            .filter(|s| s.starts_with(|c: char| c.is_ascii_digit()))
    })?;
    let mut parts = v
        .split(|c: char| !c.is_ascii_digit())
        .map(|p| p.parse().ok());
    Some((
        parts.next()??,
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
    ))
}

fn output(bin: &Path, args: &[OsString]) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .args(["--color", "never"])
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.output()
}

/// 检测 ovnfs：命令存在、版本满足、守护进程可以响应。
pub fn detect(configured: Option<&str>) -> (OvnfsStatus, Option<Ovnfs>) {
    let mut status = OvnfsStatus {
        available: false,
        path: None,
        version: None,
        problem: Some("未检测到 ovnfs".into()),
    };
    let Some(bin) = candidates(configured).into_iter().find(|p| p.is_file()) else {
        return (status, None);
    };
    status.path = Some(bin.display().to_string());
    let raw = match output(&bin, &[OsString::from("--version")]) {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => {
            status.problem = Some("ovnfs 无法运行".into());
            return (status, None);
        }
    };
    status.version = Some(raw.clone());
    match parse_version(&raw) {
        Some(v) if v >= MIN_VERSION => {}
        _ => {
            status.problem = Some(format!(
                "ovnfs 版本过低（需要 {}.{}.{} 或更高）",
                MIN_VERSION.0, MIN_VERSION.1, MIN_VERSION.2
            ));
            return (status, None);
        }
    }
    let o = Ovnfs { bin };
    if let Err(e) = o.list() {
        status.problem = Some(format!("ovnfs 守护进程不可用：{e}"));
        return (status, None);
    }
    status.available = true;
    status.problem = None;
    (status, Some(o))
}

impl Ovnfs {
    fn call(&self, g: Option<&Git>, args: Vec<OsString>) -> Result<String> {
        let mut full = args;
        full.push("--json".into());
        let started = std::time::Instant::now();
        if let Some(g) = g {
            let shown: Vec<_> = full.iter().map(|a| a.to_string_lossy()).collect();
            g.emit(LogKind::Cmd, format!("ovnfs {}", shown.join(" ")));
        }
        let out = output(&self.bin, &full);
        if let Some(g) = g {
            // 输出行须在退出事件之前，才会归入这条命令。
            if let Ok(o) = &out {
                for (kind, bytes) in [(LogKind::Stdout, &o.stdout), (LogKind::Stderr, &o.stderr)] {
                    for line in String::from_utf8_lossy(bytes)
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                    {
                        g.emit(kind, line.to_string());
                    }
                }
            }
            g.emit_exit(out.as_ref().ok().and_then(|o| o.status.code()), started);
        }
        let out = out?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let msg = if stderr.is_empty() {
                stdout.trim().to_string()
            } else {
                stderr
            };
            return invalid(format!("ovnfs 命令失败：{msg}"));
        }
        Ok(stdout)
    }

    pub fn list(&self) -> Result<Vec<Checkout>> {
        parse_ls(&self.call(None, vec!["ls".into()])?)
    }

    /// 在 `source` 上打开一个检出 `rev` 的 checkout。
    pub fn new_checkout(&self, g: &Git, source: &Path, name: &str, rev: &str) -> Result<Checkout> {
        let out = self.call(
            Some(g),
            vec![
                "new".into(),
                source.into(),
                format!("--name={name}").into(),
                format!("--rev={rev}").into(),
            ],
        )?;
        parse_new(&out)
    }

    /// 只删除记录中的那个实例；`force` 允许丢弃仓库中没有的提交。
    pub fn remove(&self, g: &Git, name: &str, id: &str, force: bool) -> Result<()> {
        let mut args: Vec<OsString> =
            vec!["rm".into(), name.into(), format!("--if-id={id}").into()];
        if force {
            args.push("--force".into());
        }
        self.call(Some(g), args).map(|_| ())
    }
}

fn parse_ls(out: &str) -> Result<Vec<Checkout>> {
    serde_json::from_str::<LsReply>(out)
        .map(|r| r.checkouts)
        .map_err(|e| SyncError::Invalid(format!("无法解析 ovnfs ls 输出：{e}")))
}

fn parse_new(out: &str) -> Result<Checkout> {
    serde_json::from_str::<NewReply>(out)
        .map(|r| r.checkout)
        .map_err(|e| SyncError::Invalid(format!("无法解析 ovnfs new 输出：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(
            parse_version("ovnfs v0.12.0 go1.27.3 darwin/arm64"),
            Some((0, 12, 0))
        );
        assert_eq!(parse_version("ovnfs v1.3"), Some((1, 3, 0)));
        assert_eq!(parse_version("ovnfs dev"), None);
        assert!(parse_version("ovnfs v0.11.9").unwrap() < MIN_VERSION);
    }

    #[test]
    fn parses_replies() {
        let new = r#"{"checkout":{"name":"p-a","id":"ZP5","path":"/c/p-a","source":"/r","base":"b_1","git":true,"dirty":false,"created":"x","touched":"x"},"capture":{"files":0},"warnings":[]}"#;
        let c = parse_new(new).unwrap();
        assert_eq!(
            (c.name.as_str(), c.id.as_str(), c.path.as_str()),
            ("p-a", "ZP5", "/c/p-a")
        );
        let ls = r#"{"checkouts":[{"name":"p-a","id":"ZP5","path":"/c/p-a","source":"/r","dirty":true}]}"#;
        let l = parse_ls(ls).unwrap();
        assert!(l[0].dirty);
        assert_eq!(parse_ls("{}").unwrap(), vec![]);
        assert!(parse_new("{}").is_err());
    }
}
