//! 外网镜像：按序导入内网更新包。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use crate::args;
use crate::core::error::{conflict, invalid, stale, Result};
use crate::core::git::{bundle, refs, repo, Git};
use crate::core::package::{self, Kind, Manifest, PackageEntry};
use crate::core::store::{self, OperationLock};

const ROLE_KEY: &str = "offlineSync.role";
const ROLE: &str = "ext-mirror-v3";

/// 外网同步记录，保存在外网镜像内。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtranetState {
    pub repo_id: String,
    pub mainline: String,
    pub series: String,
    pub seq: u32,
    pub kind: Kind,
    pub payload: String,
    pub imported_at: u64,
    /// 最近一次导出的回传包序号。
    pub back_seq: u32,
}

pub fn state_path(mirror: &Path) -> PathBuf {
    mirror.join("offline-sync").join("state.v3.json")
}

pub fn load_state(mirror: &Path) -> Result<Option<ExtranetState>> {
    store::read_json_opt(&state_path(mirror))
}

pub fn save_state(mirror: &Path, state: &ExtranetState) -> Result<()> {
    store::write_json(&state_path(mirror), state)
}

pub fn is_ext_mirror(g: &Git, dir: &Path) -> bool {
    repo::is_repo(g, dir)
        && repo::is_bare(g, dir).unwrap_or(false)
        && repo::config_get(g, dir, ROLE_KEY).as_deref() == Some(ROLE)
}

/// 已初始化的外网镜像：标记正确且有导入记录。
pub fn require_mirror(g: &Git, mirror: &Path) -> Result<ExtranetState> {
    if !is_ext_mirror(g, mirror) {
        return invalid(format!(
            "{} 不是 v3 外网镜像，请先导入一个全量包",
            mirror.display()
        ));
    }
    load_state(mirror)?.map_or_else(|| invalid("外网镜像还没有导入记录，请先导入全量包"), Ok)
}

#[derive(Debug, Clone, Copy, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmReason {
    /// 同一序号组内跳过若干序号的全量包。
    FullJump,
    /// 同一序号组内比已导入更旧的全量包。
    FullRollback,
    /// 另一个序号组的全量包。
    NewSeries,
}

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "verdict")]
pub enum Verdict {
    Next,
    Imported,
    Gap { missing: Vec<u32> },
    NeedsConfirm { reason: ConfirmReason },
    Rejected { reason: String },
}

/// 包与当前记录的关系。列表与导入使用同一个判定。
pub fn classify(state: Option<&ExtranetState>, project: &str, m: &Manifest) -> Verdict {
    let reject = |r: &str| Verdict::Rejected { reason: r.into() };
    if m.project != project {
        return reject(&format!("属于其他项目（{}）", m.project));
    }
    if m.kind == Kind::Back {
        return reject("回传包，需在内网接收");
    }
    let Some(s) = state else {
        return match m.kind {
            Kind::Full => Verdict::Next,
            _ => reject("首次导入必须使用全量包"),
        };
    };
    if m.repo_id != s.repo_id {
        return reject("与外网镜像不是同一个项目（根提交不同）");
    }
    if m.series.as_deref() != Some(s.series.as_str()) {
        return match m.kind {
            Kind::Full => Verdict::NeedsConfirm {
                reason: ConfirmReason::NewSeries,
            },
            _ => reject("属于另一个序号组，请导入该组的全量包"),
        };
    }
    let next = s.seq + 1;
    match (m.kind, m.seq) {
        (_, seq) if seq == next => Verdict::Next,
        (Kind::Full, seq) if seq < s.seq => Verdict::NeedsConfirm {
            reason: ConfirmReason::FullRollback,
        },
        (_, seq) if seq <= s.seq => Verdict::Imported,
        (Kind::Full, _) => Verdict::NeedsConfirm {
            reason: ConfirmReason::FullJump,
        },
        (_, seq) => Verdict::Gap {
            missing: (next..seq).collect(),
        },
    }
}

/// 用户确认时看到的状态；导入时任何一项变化都要求重新确认。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportConfirmation {
    pub manifest_digest: String,
    pub state_series: Option<String>,
    pub state_seq: Option<u32>,
    pub mirror_refs: String,
}

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RefDiff {
    pub name: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub package: PackageEntry,
    /// 无清单或格式不兼容的包没有判定。
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MirrorInfo {
    pub ready: bool,
    pub series: Option<String>,
    pub seq: Option<u32>,
    pub kind: Option<Kind>,
    pub payload: Option<String>,
    pub imported_at: Option<u64>,
    pub back_seq: u32,
    pub branches: u32,
    pub tags: u32,
}

pub fn mirror_info(g: &Git, mirror: &Path) -> Result<MirrorInfo> {
    let ready = is_ext_mirror(g, mirror);
    let state = if ready { load_state(mirror)? } else { None };
    let refs = if ready {
        repo::public_refs(g, mirror)?
    } else {
        BTreeMap::new()
    };
    Ok(MirrorInfo {
        ready,
        series: state.as_ref().map(|s| s.series.clone()),
        seq: state.as_ref().map(|s| s.seq),
        kind: state.as_ref().map(|s| s.kind),
        payload: state.as_ref().map(|s| s.payload.clone()),
        imported_at: state.as_ref().map(|s| s.imported_at),
        back_seq: state.as_ref().map_or(0, |s| s.back_seq),
        branches: refs.keys().filter(|r| r.starts_with("refs/heads/")).count() as u32,
        tags: refs.keys().filter(|r| r.starts_with("refs/tags/")).count() as u32,
    })
}

/// 传输目录中的更新包及其判定（不含回传包），按序号组与序号排序。
pub fn queue(g: &Git, mirror: &Path, transfer: &Path, project: &str) -> Result<Vec<QueueItem>> {
    let state = if is_ext_mirror(g, mirror) {
        load_state(mirror)?
    } else {
        None
    };
    let mut items: Vec<QueueItem> = package::list(transfer)?
        .into_iter()
        .filter(|p| p.manifest.as_ref().is_none_or(|m| m.kind != Kind::Back))
        .map(|p| {
            let verdict = match (&p.manifest, &p.problem) {
                (Some(m), _) => classify(state.as_ref(), project, m),
                (None, problem) => Verdict::Rejected {
                    reason: problem.clone().unwrap_or_else(|| "无法读取清单".into()),
                },
            };
            QueueItem {
                package: p,
                verdict,
            }
        })
        .collect();
    items.sort_by_key(|i| {
        (
            i.package
                .manifest
                .as_ref()
                .map(|m| m.created_at)
                .unwrap_or(0),
            i.package.manifest.as_ref().map(|m| m.seq).unwrap_or(0),
        )
    });
    Ok(items)
}

fn refs_digest(refs: &BTreeMap<String, String>) -> String {
    let mut h = Sha256::new();
    for (name, oid) in refs {
        h.update(name.as_bytes());
        h.update(b" ");
        h.update(oid.as_bytes());
        h.update(b"\n");
    }
    package::hex(&h.finalize())
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub file: String,
    pub manifest: Manifest,
    pub verdict: Verdict,
    pub changes: Vec<RefDiff>,
    /// 需要确认时携带，原样传回导入命令。
    pub confirmation: Option<ImportConfirmation>,
}

fn current_refs(g: &Git, mirror: &Path) -> Result<BTreeMap<String, String>> {
    if is_ext_mirror(g, mirror) {
        repo::public_refs(g, mirror)
    } else {
        Ok(BTreeMap::new())
    }
}

fn confirmation_for(
    m: &Manifest,
    state: Option<&ExtranetState>,
    refs: &BTreeMap<String, String>,
) -> ImportConfirmation {
    ImportConfirmation {
        manifest_digest: m.identity(),
        state_series: state.map(|s| s.series.clone()),
        state_seq: state.map(|s| s.seq),
        mirror_refs: refs_digest(refs),
    }
}

/// 预览导入：判定、引用变化与确认对象。只读，不冻结载荷。
pub fn preview(g: &Git, mirror: &Path, payload: &Path, project: &str) -> Result<ImportPreview> {
    let name = payload
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    let m = Manifest::read(&payload.with_file_name(package::manifest_name(&name)))?;
    let state = if is_ext_mirror(g, mirror) {
        load_state(mirror)?
    } else {
        None
    };
    let refs = current_refs(g, mirror)?;
    let verdict = classify(state.as_ref(), project, &m);
    let changes = refs::diff(&refs, &m.ref_map())
        .into_iter()
        .map(|u| RefDiff {
            name: u.name,
            old: u.old,
            new: u.new,
        })
        .collect();
    let confirmation = matches!(verdict, Verdict::NeedsConfirm { .. })
        .then(|| confirmation_for(&m, state.as_ref(), &refs));
    Ok(ImportPreview {
        file: name,
        manifest: m,
        verdict,
        changes,
        confirmation,
    })
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub file: String,
    pub seq: u32,
    pub series: String,
    pub kind: Kind,
    pub added: u32,
    pub updated: u32,
    pub deleted: u32,
}

/// 新建外网镜像：裸仓库、对象格式与包一致、打上标记、拒绝推送。
fn init_mirror(g: &Git, mirror: &Path, object_format: &str) -> Result<()> {
    fs::create_dir_all(mirror)?;
    g.run(
        mirror,
        args!["init", "--bare", format!("--object-format={object_format}")],
    )?;
    g.run(mirror, args!["config", ROLE_KEY, ROLE])?;
    let hook = mirror.join("hooks").join("pre-receive");
    fs::create_dir_all(hook.parent().expect("hook dir"))?;
    fs::write(
        &hook,
        "#!/bin/sh\necho 'offline-sync: 外网镜像只读，请使用回传包把修改带回内网' >&2\nexit 1\n",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// 导入一个更新包。需要确认的包必须携带与当前状态一致的确认。
pub fn import(
    g: &Git,
    mirror: &Path,
    payload: &Path,
    project: &str,
    confirmation: Option<&ImportConfirmation>,
) -> Result<ImportOutcome> {
    let frozen = package::freeze(payload)?;
    let m = &frozen.manifest;
    let fresh = !mirror.exists() || !repo::is_nonempty_dir(mirror);
    if !fresh && !is_ext_mirror(g, mirror) {
        return conflict(format!(
            "{} 不是本应用创建的 v3 外网镜像，请选择空目录（不会修改该目录）",
            mirror.display()
        ));
    }
    let _lock = OperationLock::acquire(mirror)?;
    let format = bundle::object_format(&frozen.path)?;
    if fresh {
        if m.kind != Kind::Full {
            return invalid("首次导入必须使用全量包");
        }
        init_mirror(g, mirror, &format)?;
    } else {
        let mirror_format = g
            .query(mirror, args!["rev-parse", "--show-object-format"])?
            .trim()
            .to_string();
        if mirror_format != format {
            return invalid(format!(
                "包的对象格式 {format} 与外网镜像 {mirror_format} 不一致"
            ));
        }
    }
    let state = load_state(mirror)?;
    let before = repo::public_refs(g, mirror)?;
    match classify(state.as_ref(), project, m) {
        Verdict::Next => {}
        Verdict::Imported => return invalid(format!("#{} 已导入", m.seq)),
        Verdict::Gap { missing } => {
            let list: Vec<String> = missing.iter().map(|s| format!("#{s}")).collect();
            return invalid(format!("缺少 {}，请按顺序导入", list.join("、")));
        }
        Verdict::Rejected { reason } => return invalid(reason),
        Verdict::NeedsConfirm { .. } => {
            let Some(c) = confirmation else {
                return invalid("该包需要确认引用变化后才能导入");
            };
            if *c != confirmation_for(m, state.as_ref(), &before) {
                return stale("外网镜像或包已变化，请刷新后重新确认");
            }
        }
    }
    g.check_cancelled()?;

    let wanted = m.ref_map();
    bundle::unpack(g, mirror, &frozen.path, &wanted)?;
    let main = format!("refs/heads/{}", m.mainline);
    let main_oid = wanted
        .get(&main)
        .ok_or_else(|| crate::core::error::SyncError::Invalid("包中缺少主线分支".into()))?;
    if repo::repo_id(g, mirror, main_oid)? != m.repo_id {
        return invalid("清单的项目身份与包中的主线分支不一致");
    }
    g.check_cancelled()?;
    let updates = refs::diff(&before, &wanted);
    refs::apply(g, mirror, &updates, &|| Ok(()))?;
    g.run(mirror, args!["symbolic-ref", "HEAD", &main])?;
    let next = ExtranetState {
        repo_id: m.repo_id.clone(),
        mainline: m.mainline.clone(),
        series: m.series.clone().unwrap_or_default(),
        seq: m.seq,
        kind: m.kind,
        payload: m.payload.file.clone(),
        imported_at: package::now_secs(),
        back_seq: state.as_ref().map_or(0, |s| s.back_seq),
    };
    save_state(mirror, &next)?;
    g.info(format!("已导入 {}", m.payload.file));
    Ok(ImportOutcome {
        file: m.payload.file.clone(),
        seq: m.seq,
        series: next.series,
        kind: m.kind,
        added: updates.iter().filter(|u| u.old.is_none()).count() as u32,
        updated: updates
            .iter()
            .filter(|u| u.old.is_some() && u.new.is_some())
            .count() as u32,
        deleted: updates.iter().filter(|u| u.new.is_none()).count() as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::package::{Payload, RefEntry};

    const OID: &str = "1111111111111111111111111111111111111111";

    fn state(series: &str, seq: u32) -> ExtranetState {
        ExtranetState {
            repo_id: OID.into(),
            mainline: "main".into(),
            series: series.into(),
            seq,
            kind: Kind::Incr,
            payload: String::new(),
            imported_at: 0,
            back_seq: 0,
        }
    }

    fn m(kind: Kind, series: &str, seq: u32) -> Manifest {
        Manifest {
            format: 3,
            kind,
            project: "p".into(),
            repo_id: OID.into(),
            mainline: "main".into(),
            series: Some(series.into()),
            seq,
            created_at: 0,
            tool: String::new(),
            payload: Payload {
                file: "x.bundle".into(),
                size: 0,
                sha256: "0".repeat(64),
            },
            refs: vec![RefEntry {
                name: "refs/heads/main".into(),
                oid: OID.into(),
                base: None,
            }],
        }
    }

    #[test]
    fn classifies_against_state() {
        let s = state("A", 3);
        let c = |k, series, seq| classify(Some(&s), "p", &m(k, series, seq));
        assert_eq!(c(Kind::Incr, "A", 4), Verdict::Next);
        assert_eq!(c(Kind::Incr, "A", 3), Verdict::Imported);
        assert_eq!(c(Kind::Incr, "A", 2), Verdict::Imported);
        assert_eq!(
            c(Kind::Incr, "A", 6),
            Verdict::Gap {
                missing: vec![4, 5]
            }
        );
        assert_eq!(c(Kind::Full, "A", 4), Verdict::Next);
        assert_eq!(c(Kind::Full, "A", 3), Verdict::Imported);
        assert_eq!(
            c(Kind::Full, "A", 7),
            Verdict::NeedsConfirm {
                reason: ConfirmReason::FullJump
            }
        );
        assert_eq!(
            c(Kind::Full, "A", 1),
            Verdict::NeedsConfirm {
                reason: ConfirmReason::FullRollback
            }
        );
        assert_eq!(
            c(Kind::Full, "B", 1),
            Verdict::NeedsConfirm {
                reason: ConfirmReason::NewSeries
            }
        );
        assert!(matches!(c(Kind::Incr, "B", 4), Verdict::Rejected { .. }));
        assert!(matches!(
            classify(Some(&s), "other", &m(Kind::Incr, "A", 4)),
            Verdict::Rejected { .. }
        ));
        assert_eq!(classify(None, "p", &m(Kind::Full, "A", 9)), Verdict::Next);
        assert!(matches!(
            classify(None, "p", &m(Kind::Incr, "A", 1)),
            Verdict::Rejected { .. }
        ));
    }
}
