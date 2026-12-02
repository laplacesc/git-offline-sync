//! v3 同步包：清单、命名、包身份、冻结副本、原子发布与列表。

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use super::error::{conflict, invalid, Result, SyncError};
use super::store::{self, OperationLock};

pub const FORMAT: u32 = 3;
const BUNDLE_EXT: &str = "bundle";
const MANIFEST_SUFFIX: &str = ".manifest.json";
const PENDING_SUFFIX: &str = ".pending";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Full,
    Incr,
    Back,
}

impl Kind {
    fn slug(self) -> &'static str {
        match self {
            Kind::Full => "full",
            Kind::Incr => "incr",
            Kind::Back => "back",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Payload {
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefEntry {
    pub name: String,
    pub oid: String,
    /// 回传包中分支的基准分支（不含 `refs/heads/`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub kind: Kind,
    /// 包前缀（项目标识）。
    pub project: String,
    /// 主线分支最早的根提交。
    pub repo_id: String,
    pub mainline: String,
    /// 全量/增量包所属的序号组；回传包没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    pub seq: u32,
    pub created_at: u64,
    pub tool: String,
    pub payload: Payload,
    pub refs: Vec<RefEntry>,
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn valid_oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64)
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && s.bytes().any(|b| b != b'0')
}

/// 只接受分支与标签，并遵守 `git check-ref-format` 的主要规则。
fn valid_ref(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix("refs/heads/")
        .or_else(|| name.strip_prefix("refs/tags/"))
    else {
        return false;
    };
    !rest.is_empty()
        && !rest.ends_with('.')
        && !rest.ends_with('/')
        && !rest.contains("..")
        && !rest.contains("@{")
        && rest != "@"
        && !rest
            .chars()
            .any(|c| c.is_control() || " ~^:?*[\\".contains(c))
        && rest
            .split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.') && !p.ends_with(".lock"))
}

pub fn valid_branch(name: &str) -> bool {
    !name.starts_with('-') && name != "HEAD" && valid_ref(&format!("refs/heads/{name}"))
}

/// 项目包前缀：字母、数字、`.`、`_`、`-`，不以 `-` 或 `.` 开头。
pub fn valid_project(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with(['-', '.'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// 包文件名：`<项目>-full|incr-<序号>-<序号组前 8 位>.bundle`，回传为 `<项目>-back-<序号>.bundle`。
pub fn payload_name(project: &str, kind: Kind, seq: u32, series: Option<&str>) -> String {
    match (kind, series) {
        (Kind::Back, _) | (_, None) => format!("{project}-{}-{seq:04}.{BUNDLE_EXT}", kind.slug()),
        (_, Some(series)) => {
            let short: String = series.chars().filter(|c| *c != '-').take(8).collect();
            format!("{project}-{}-{seq:04}-{short}.{BUNDLE_EXT}", kind.slug())
        }
    }
}

pub fn manifest_name(payload: &str) -> String {
    let stem = payload
        .strip_suffix(&format!(".{BUNDLE_EXT}"))
        .unwrap_or(payload);
    format!("{stem}{MANIFEST_SUFFIX}")
}

fn pending_name(payload: &str) -> String {
    format!("{payload}{PENDING_SUFFIX}")
}

impl Manifest {
    pub fn validate(&self) -> Result<()> {
        if self.format != FORMAT {
            return invalid("包格式不兼容");
        }
        if !valid_project(&self.project) {
            return invalid(format!("清单中的项目名无效：{}", self.project));
        }
        if !valid_oid(&self.repo_id) {
            return invalid("清单中的仓库身份无效");
        }
        if !valid_branch(&self.mainline) {
            return invalid(format!("清单中的主线分支无效：{}", self.mainline));
        }
        if self.seq == 0 {
            return invalid("清单序号必须从 1 开始");
        }
        let file = &self.payload.file;
        if file.is_empty()
            || file.contains(['/', '\\'])
            || !file.ends_with(&format!(".{BUNDLE_EXT}"))
            || file.starts_with('.')
        {
            return invalid(format!("清单中的载荷文件名无效：{file}"));
        }
        if self.payload.sha256.len() != 64
            || !self.payload.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return invalid("清单中的载荷摘要无效");
        }
        if self.refs.is_empty() {
            return invalid("清单中没有引用");
        }
        let mut names = BTreeSet::new();
        for r in &self.refs {
            if !valid_ref(&r.name) {
                return invalid(format!("清单中的引用名无效：{}", r.name));
            }
            if !valid_oid(&r.oid) || r.oid.len() != self.repo_id.len() {
                return invalid(format!("清单中的对象 ID 无效：{}", r.name));
            }
            if !names.insert(r.name.as_str()) {
                return invalid(format!("清单中的引用重复：{}", r.name));
            }
        }
        match self.kind {
            Kind::Full | Kind::Incr => {
                if self.series.as_deref().is_none_or(|s| s.trim().is_empty()) {
                    return invalid("全量/增量包缺少序号组");
                }
                if self.refs.iter().any(|r| r.base.is_some()) {
                    return invalid("全量/增量包的引用不应带基准分支");
                }
                let main = format!("refs/heads/{}", self.mainline);
                if !self.refs.iter().any(|r| r.name == main) {
                    return invalid(format!("包中缺少主线分支 {}", self.mainline));
                }
            }
            Kind::Back => {
                if self.series.is_some() {
                    return invalid("回传包不应带序号组");
                }
                for r in &self.refs {
                    if !r.name.starts_with("refs/heads/") {
                        return invalid(format!("回传包只能包含分支：{}", r.name));
                    }
                    if !r.base.as_deref().is_some_and(valid_branch) {
                        return invalid(format!("回传分支缺少有效的基准分支：{}", r.name));
                    }
                }
            }
        }
        Ok(())
    }

    /// 包身份：规范化清单（去掉创建时间和文件名）的 SHA-256，已含载荷摘要。
    pub fn identity(&self) -> String {
        let mut value = serde_json::to_value(self).expect("manifest serializes");
        if let Some(obj) = value.as_object_mut() {
            obj.remove("createdAt");
            if let Some(p) = obj.get_mut("payload").and_then(|p| p.as_object_mut()) {
                p.remove("file");
            }
        }
        hex(&Sha256::digest(
            serde_json::to_vec(&value).expect("value serializes"),
        ))
    }

    /// 引用名 → 对象。
    pub fn ref_map(&self) -> std::collections::BTreeMap<String, String> {
        self.refs
            .iter()
            .map(|r| (r.name.clone(), r.oid.clone()))
            .collect()
    }

    /// 读取并严格解析清单；先判定格式版本，旧格式给出明确提示。
    pub fn read(path: &Path) -> Result<Manifest> {
        let bytes = fs::read(path)?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| SyncError::Invalid(format!("清单无法解析：{e}")))?;
        if value.get("format").and_then(|f| f.as_u64()) != Some(FORMAT as u64) {
            return invalid("包格式不兼容（不是 v3 同步包），请用 v3 重新导出");
        }
        let m: Manifest = serde_json::from_value(value)
            .map_err(|e| SyncError::Invalid(format!("清单无效：{e}")))?;
        m.validate()?;
        Ok(m)
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 计算文件的大小与 SHA-256。
pub fn digest_file(path: &Path) -> Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((size, hex(&hasher.finalize())))
}

/// 载荷的私有冻结副本：之后的所有 Git 操作只读这份副本，传输介质上的文件被
/// 替换或截断都不会影响已经校验过的内容。
#[derive(Debug)]
pub struct Frozen {
    _dir: tempfile::TempDir,
    pub path: PathBuf,
    pub manifest: Manifest,
}

/// 读取清单、复制载荷到临时目录，同时计算摘要并与清单比对。
pub fn freeze(payload: &Path) -> Result<Frozen> {
    let name = payload
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| SyncError::Invalid("包文件名无效".into()))?;
    let manifest_path = payload.with_file_name(manifest_name(name));
    if !manifest_path.exists() {
        return invalid(format!("缺少清单文件：{}", manifest_path.display()));
    }
    let manifest = Manifest::read(&manifest_path)?;
    if manifest.payload.file != name {
        return invalid(format!(
            "清单记录的文件名 {} 与实际文件 {name} 不一致",
            manifest.payload.file
        ));
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(name);
    let mut src = File::open(payload)?;
    let mut dst = File::create(&path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0u64;
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buf[..n]);
        dst.write_all(&buf[..n])?;
    }
    dst.sync_all()?;
    if size != manifest.payload.size || hex(&hasher.finalize()) != manifest.payload.sha256 {
        return invalid("包文件不完整或已损坏（大小或 SHA-256 与清单不符），请重新拷贝");
    }
    Ok(Frozen {
        _dir: dir,
        path,
        manifest,
    })
}

/// 发布中断后可以继续完成的日志。存在期间对应的包被 `.pending` 标记隐藏。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    staging: PathBuf,
    transfer: PathBuf,
    payload: String,
    manifest: Manifest,
    state_path: PathBuf,
    state: serde_json::Value,
}

/// 隐藏的暂存目录，与传输目录同一文件系统以便原子 rename。
pub fn staging_dir(transfer: &Path) -> Result<tempfile::TempDir> {
    fs::create_dir_all(transfer)?;
    Ok(tempfile::Builder::new()
        .prefix(".offline-sync-staging-")
        .tempdir_in(transfer)?)
}

/// 原子发布：`staged` 是暂存目录中已校验的载荷。按日志顺序：
/// 写日志 → 标记 pending → 移入载荷 → 写清单 → 写状态 → 清理。
pub fn publish<S: Serialize>(
    staging: tempfile::TempDir,
    transfer: &Path,
    manifest: &Manifest,
    journal_path: &Path,
    state_path: &Path,
    state: &S,
) -> Result<()> {
    manifest.validate()?;
    let _lock = OperationLock::acquire(transfer)?;
    let payload = &manifest.payload.file;
    for name in [payload.clone(), manifest_name(payload)] {
        if fs::symlink_metadata(transfer.join(&name)).is_ok() {
            return conflict(format!(
                "传输目录中已存在同名文件 {name}，请移走后重试（不会覆盖已有文件）"
            ));
        }
    }
    if !staging.path().join(payload).is_file() {
        return invalid("暂存载荷不存在");
    }
    // Windows 的 FlushFileBuffers 要求写权限，只读句柄会返回拒绝访问。
    OpenOptions::new()
        .write(true)
        .open(staging.path().join(payload))?
        .sync_all()?;
    let journal = Journal {
        staging: staging.keep(),
        transfer: transfer.to_path_buf(),
        payload: payload.clone(),
        manifest: manifest.clone(),
        state_path: state_path.to_path_buf(),
        state: serde_json::to_value(state)?,
    };
    store::atomic_write(journal_path, &serde_json::to_vec_pretty(&journal)?)?;
    finish(&journal, journal_path)
}

fn finish(j: &Journal, journal_path: &Path) -> Result<()> {
    let marker = j.transfer.join(pending_name(&j.payload));
    store::atomic_write(&marker, b"")?;
    let staged = j.staging.join(&j.payload);
    let target = j.transfer.join(&j.payload);
    if staged.exists() {
        fs::rename(&staged, &target)?;
    } else if !target.exists() {
        return invalid(format!(
            "无法完成上次导出：暂存载荷与目标 {} 都不存在",
            target.display()
        ));
    }
    store::atomic_write(
        &j.transfer.join(manifest_name(&j.payload)),
        &serde_json::to_vec_pretty(&j.manifest)?,
    )?;
    store::write_json(&j.state_path, &j.state)?;
    fs::remove_file(&marker)?;
    fs::remove_file(journal_path)?;
    let _ = fs::remove_dir_all(&j.staging);
    Ok(())
}

/// 完成中断的发布。返回已完成的包名。
pub fn recover(journal_path: &Path) -> Result<Option<String>> {
    let Some(j) = store::read_json_opt::<Journal>(journal_path)? else {
        return Ok(None);
    };
    let _lock = OperationLock::acquire(&j.transfer)?;
    finish(&j, journal_path)?;
    Ok(Some(j.payload))
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PackageEntry {
    pub file: String,
    pub path: String,
    pub size: u64,
    pub modified: u64,
    pub manifest: Option<Manifest>,
    /// 不可用原因：缺少清单、格式不兼容、清单无效。
    pub problem: Option<String>,
}

/// 列出传输目录中的包（不读取载荷内容），按文件名排序。
pub fn list(transfer: &Path) -> Result<Vec<PackageEntry>> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(transfer) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.starts_with('.') || !name.ends_with(&format!(".{BUNDLE_EXT}")) {
            continue;
        }
        let meta = entry.metadata()?;
        if !meta.is_file() || transfer.join(pending_name(&name)).exists() {
            continue;
        }
        let manifest_path = transfer.join(manifest_name(&name));
        let (manifest, problem) = if !manifest_path.exists() {
            (None, Some("缺少清单".to_string()))
        } else {
            match Manifest::read(&manifest_path) {
                Ok(m) if m.payload.file != name => {
                    (None, Some("清单记录的文件名与实际文件不一致".to_string()))
                }
                Ok(m) => (Some(m), None),
                Err(e) => (None, Some(e.to_string())),
            }
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(PackageEntry {
            path: entry.path().to_string_lossy().into_owned(),
            file: name,
            size: meta.len(),
            modified,
            manifest,
            problem,
        });
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OID: &str = "1111111111111111111111111111111111111111";

    fn manifest(kind: Kind) -> Manifest {
        Manifest {
            format: FORMAT,
            kind,
            project: "proj".into(),
            repo_id: OID.into(),
            mainline: "main".into(),
            series: (kind != Kind::Back).then(|| "1a2b3c4d-0000-0000-0000-000000000000".into()),
            seq: 1,
            created_at: 1,
            tool: "3.0.0".into(),
            payload: Payload {
                file: payload_name("proj", kind, 1, Some("1a2b3c4d-0000")),
                size: 0,
                sha256: "0".repeat(64),
            },
            refs: vec![RefEntry {
                name: "refs/heads/main".into(),
                oid: OID.into(),
                base: (kind == Kind::Back).then(|| "main".into()),
            }],
        }
    }

    #[test]
    fn names_packages() {
        assert_eq!(
            payload_name("proj", Kind::Incr, 12, Some("1a2b-3c4d-5e")),
            "proj-incr-0012-1a2b3c4d.bundle"
        );
        assert_eq!(
            payload_name("proj", Kind::Back, 3, None),
            "proj-back-0003.bundle"
        );
        assert_eq!(
            manifest_name("proj-back-0003.bundle"),
            "proj-back-0003.manifest.json"
        );
    }

    #[test]
    fn validates_refs_and_kinds() {
        manifest(Kind::Full).validate().unwrap();
        manifest(Kind::Back).validate().unwrap();
        let mut m = manifest(Kind::Full);
        m.refs.push(m.refs[0].clone());
        assert!(m.validate().is_err(), "duplicate ref");
        let mut m = manifest(Kind::Full);
        m.refs[0].name = "refs/remotes/origin/main".into();
        assert!(m.validate().is_err(), "non public ref");
        let mut m = manifest(Kind::Full);
        m.refs[0].oid = "0".repeat(40);
        assert!(m.validate().is_err(), "zero oid");
        let mut m = manifest(Kind::Incr);
        m.series = None;
        assert!(m.validate().is_err(), "incr without series");
        let mut m = manifest(Kind::Back);
        m.refs[0].name = "refs/tags/v1".into();
        assert!(m.validate().is_err(), "back with tag");
        for bad in ["a..b", "-x", "HEAD", "a.lock", ".a", "a b", "a~1", "a/"] {
            assert!(!valid_branch(bad), "{bad}");
        }
        assert!(valid_branch("feature/x-1"));
    }

    #[test]
    fn rejects_old_or_unknown_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.manifest.json");
        fs::write(&p, r#"{"version":1,"kind":"full"}"#).unwrap();
        assert!(Manifest::read(&p)
            .unwrap_err()
            .to_string()
            .contains("不兼容"));
        let mut v = serde_json::to_value(manifest(Kind::Full)).unwrap();
        v["extra"] = 1.into();
        fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(Manifest::read(&p).is_err());
    }

    #[test]
    fn identity_ignores_file_name_and_time() {
        let a = manifest(Kind::Full);
        let mut b = a.clone();
        b.created_at = 99;
        b.payload.file = "renamed.bundle".into();
        assert_eq!(a.identity(), b.identity());
        b.payload.sha256 = "1".repeat(64);
        assert_ne!(a.identity(), b.identity());
    }

    fn write_package(dir: &Path, m: &mut Manifest, body: &[u8]) -> PathBuf {
        let (size, sha) = {
            let tmp = dir.join(".tmp");
            fs::write(&tmp, body).unwrap();
            let d = digest_file(&tmp).unwrap();
            fs::remove_file(&tmp).unwrap();
            d
        };
        m.payload.size = size;
        m.payload.sha256 = sha;
        let p = dir.join(&m.payload.file);
        fs::write(&p, body).unwrap();
        fs::write(
            dir.join(manifest_name(&m.payload.file)),
            serde_json::to_vec(m).unwrap(),
        )
        .unwrap();
        p
    }

    #[test]
    fn freeze_detects_truncation_and_name_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = manifest(Kind::Full);
        let p = write_package(dir.path(), &mut m, b"payload bytes");
        let frozen = freeze(&p).unwrap();
        assert_eq!(fs::read(&frozen.path).unwrap(), b"payload bytes");
        fs::write(&p, b"payload").unwrap();
        assert!(freeze(&p).unwrap_err().to_string().contains("不完整"));
        let renamed = dir.path().join("other.bundle");
        fs::write(&renamed, b"payload bytes").unwrap();
        fs::copy(
            dir.path().join(manifest_name(&m.payload.file)),
            dir.path().join("other.manifest.json"),
        )
        .unwrap();
        assert!(freeze(&renamed).unwrap_err().to_string().contains("不一致"));
    }

    #[test]
    fn publish_refuses_overwrite_and_recovers_after_interruption() {
        let root = tempfile::tempdir().unwrap();
        let transfer = root.path().join("transfer");
        let journal = root.path().join("mirror/offline-sync/export-pending.json");
        let state = root.path().join("mirror/offline-sync/state.v3.json");
        let mut m = manifest(Kind::Full);
        let staging = staging_dir(&transfer).unwrap();
        fs::write(staging.path().join(&m.payload.file), b"x").unwrap();
        let (size, sha) = digest_file(&staging.path().join(&m.payload.file)).unwrap();
        m.payload.size = size;
        m.payload.sha256 = sha;

        // 模拟“载荷已移入、写状态前中断”：日志存在、标记存在。
        let j = Journal {
            staging: staging.keep(),
            transfer: transfer.clone(),
            payload: m.payload.file.clone(),
            manifest: m.clone(),
            state_path: state.clone(),
            state: serde_json::json!({ "seq": 1 }),
        };
        store::atomic_write(&journal, &serde_json::to_vec(&j).unwrap()).unwrap();
        fs::rename(j.staging.join(&j.payload), transfer.join(&j.payload)).unwrap();
        fs::write(transfer.join(pending_name(&j.payload)), b"").unwrap();
        assert!(
            list(&transfer).unwrap().is_empty(),
            "pending package hidden"
        );

        assert_eq!(recover(&journal).unwrap(), Some(m.payload.file.clone()));
        assert!(!journal.exists());
        let listed = list(&transfer).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].manifest.as_ref(), Some(&m));
        let saved: serde_json::Value = store::read_json(&state).unwrap();
        assert_eq!(saved["seq"], 1);

        let staging = staging_dir(&transfer).unwrap();
        fs::write(staging.path().join(&m.payload.file), b"x").unwrap();
        let err = publish(staging, &transfer, &m, &journal, &state, &1).unwrap_err();
        assert!(matches!(err, SyncError::Conflict(_)));
    }

    #[test]
    fn lists_problems() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("lonely.bundle"), b"x").unwrap();
        fs::write(dir.path().join("old.bundle"), b"x").unwrap();
        fs::write(dir.path().join("old.manifest.json"), r#"{"version":2}"#).unwrap();
        let l = list(dir.path()).unwrap();
        assert_eq!(l[0].problem.as_deref(), Some("缺少清单"));
        assert!(l[1].problem.as_deref().unwrap().contains("不兼容"));
    }
}
