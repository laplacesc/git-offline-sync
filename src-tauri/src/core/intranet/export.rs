//! 内网镜像与更新包导出。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::args;
use crate::core::error::{conflict, invalid, Result};
use crate::core::git::{bundle, repo, Git};
use crate::core::package::{self, Kind, Manifest, Payload, RefEntry};
use crate::core::store::{self, OperationLock};

/// 内网同步记录，保存在镜像目录内。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IntranetState {
    pub repo_id: String,
    pub series: String,
    pub seq: u32,
    pub kind: Kind,
    pub payload: String,
    pub refs: BTreeMap<String, String>,
    pub exported_at: u64,
}

pub fn state_path(mirror: &Path) -> PathBuf {
    mirror.join("offline-sync").join("state.v3.json")
}

fn journal_path(mirror: &Path) -> PathBuf {
    mirror.join("offline-sync").join("export-pending.json")
}

pub fn load_state(mirror: &Path) -> Result<Option<IntranetState>> {
    store::read_json_opt(&state_path(mirror))
}

#[derive(Debug, Clone)]
pub struct ExportSpec<'a> {
    pub project: &'a str,
    pub mainline: &'a str,
    pub mirror: &'a Path,
    pub transfer: &'a Path,
    pub fetch: bool,
    pub force_full: bool,
}

#[derive(Debug, Clone, Default, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RefChanges {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub deleted: Vec<String>,
}

impl RefChanges {
    pub fn between(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Self {
        let mut c = RefChanges::default();
        for (name, oid) in after {
            match before.get(name) {
                None => c.added.push(name.clone()),
                Some(old) if old != oid => c.updated.push(name.clone()),
                _ => {}
            }
        }
        c.deleted = before
            .keys()
            .filter(|n| !after.contains_key(*n))
            .cloned()
            .collect();
        c
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.deleted.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LastExport {
    pub series: String,
    pub seq: u32,
    pub kind: Kind,
    pub payload: String,
    pub exported_at: u64,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MirrorStatus {
    /// 镜像目录是本应用可用的裸镜像。
    pub ready: bool,
    pub branches: u32,
    pub tags: u32,
    /// 最近一次从 GitLab 拉取的时间（秒）。
    pub fetched_at: Option<u64>,
    pub last_export: Option<LastExport>,
    /// 相对上次导出的引用变化；从未导出时为 None。
    pub changes: Option<RefChanges>,
    /// 中断的导出等待完成。
    pub pending_export: bool,
}

fn mtime(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn ensure_mirror(g: &Git, mirror: &Path) -> Result<()> {
    if !repo::is_repo(g, mirror) || !repo::is_bare(g, mirror)? {
        return invalid(format!("{} 不是镜像仓库，请先建立镜像", mirror.display()));
    }
    Ok(())
}

pub fn status(g: &Git, mirror: &Path) -> Result<MirrorStatus> {
    if !repo::is_repo(g, mirror) || !repo::is_bare(g, mirror).unwrap_or(false) {
        return Ok(MirrorStatus {
            ready: false,
            branches: 0,
            tags: 0,
            fetched_at: None,
            last_export: None,
            changes: None,
            pending_export: false,
        });
    }
    let refs = repo::public_refs(g, mirror)?;
    let state = load_state(mirror)?;
    Ok(MirrorStatus {
        ready: true,
        branches: refs.keys().filter(|r| r.starts_with("refs/heads/")).count() as u32,
        tags: refs.keys().filter(|r| r.starts_with("refs/tags/")).count() as u32,
        fetched_at: mtime(&mirror.join("FETCH_HEAD")),
        changes: state.as_ref().map(|s| RefChanges::between(&s.refs, &refs)),
        last_export: state.map(|s| LastExport {
            series: s.series,
            seq: s.seq,
            kind: s.kind,
            payload: s.payload,
            exported_at: s.exported_at,
        }),
        pending_export: journal_path(mirror).exists(),
    })
}

/// 从 GitLab 克隆镜像。目标必须不存在或为空。
pub fn create_mirror(g: &Git, url: &str, mirror: &Path) -> Result<MirrorStatus> {
    if url.trim().is_empty() || url.trim_start().starts_with('-') {
        return invalid("GitLab 地址无效");
    }
    if !repo::can_clone_into(mirror) {
        return conflict(format!(
            "{} 已有内容，请选择一个空目录（不会删除或覆盖其中文件）",
            mirror.display()
        ));
    }
    let _lock = OperationLock::acquire(mirror)?;
    g.run_nocwd(args!["clone", "--mirror", "--", url.trim(), mirror])?;
    status(g, mirror)
}

/// 从 GitLab 拉取并同步删除。
pub fn fetch(g: &Git, mirror: &Path) -> Result<()> {
    ensure_mirror(g, mirror)?;
    let _lock = OperationLock::acquire(mirror)?;
    g.run(mirror, args!["remote", "update", "--prune"])?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "result"
)]
pub enum ExportOutcome {
    Exported {
        file: String,
        kind: Kind,
        seq: u32,
        series: String,
        branches: u32,
        tags: u32,
        /// 本次开始了新的序号组（外网需要确认）。
        new_series: bool,
        warnings: Vec<String>,
    },
    NothingToSync,
}

/// 导出一个更新包。
pub fn export(g: &Git, spec: &ExportSpec) -> Result<ExportOutcome> {
    let mirror = spec.mirror;
    ensure_mirror(g, mirror)?;
    if !package::valid_project(spec.project) {
        return invalid(format!("包前缀无效：{}", spec.project));
    }
    let _lock = OperationLock::acquire(mirror)?;
    if let Some(done) = package::recover(&journal_path(mirror))? {
        g.info(format!("已完成上次中断的导出：{done}"));
    }
    if spec.fetch {
        g.run(mirror, args!["remote", "update", "--prune"])?;
    }
    g.check_cancelled()?;

    let refs = repo::public_refs(g, mirror)?;
    let main_ref = format!("refs/heads/{}", spec.mainline);
    if !refs.contains_key(&main_ref) {
        return invalid(format!("镜像中没有主线分支 {}", spec.mainline));
    }
    let repo_id = repo::repo_id(g, mirror, &main_ref)?;
    let state = load_state(mirror)?;
    if let Some(s) = &state {
        if s.repo_id != repo_id {
            return conflict("镜像与同步记录不是同一个项目（根提交不同），请使用新的镜像目录");
        }
        if !spec.force_full && s.refs == refs {
            g.info("没有需要同步的变化");
            return Ok(ExportOutcome::NothingToSync);
        }
    }

    let mut warnings = Vec::new();
    let new_series = state.is_none();
    let (series, seq) = match &state {
        Some(s) => (s.series.clone(), s.seq + 1),
        None => (uuid::Uuid::new_v4().to_string(), 1),
    };
    let mut kind = if spec.force_full || state.is_none() {
        Kind::Full
    } else {
        Kind::Incr
    };

    // 基线：上次导出的、仍存在于镜像中的对象。
    let mut baseline: Vec<String> = Vec::new();
    if kind == Kind::Incr {
        let old: Vec<String> = state
            .as_ref()
            .map(|s| {
                let mut v: Vec<_> = s.refs.values().cloned().collect();
                v.sort();
                v.dedup();
                v
            })
            .unwrap_or_default();
        baseline = repo::existing_objects(g, mirror, &old)?;
        if baseline.len() < old.len() {
            warnings.push("上次导出的部分对象已不在镜像中，增量包可能偏大".into());
        }
    }

    let staging = package::staging_dir(spec.transfer)?;
    let mut payload = package::payload_name(spec.project, kind, seq, Some(&series));
    let mut staged = staging.path().join(&payload);
    let full_revs: Vec<String> = refs.keys().cloned().collect();
    let mut revs = full_revs.clone();
    revs.extend(baseline.iter().map(|o| format!("^{o}")));
    let mut created = bundle::create(
        g,
        mirror,
        &staged,
        if kind == Kind::Full {
            &full_revs
        } else {
            &revs
        },
    )?;
    if !created && kind == Kind::Incr {
        // 只有引用变化、没有新对象：git 拒绝空 bundle，退回全量。
        warnings.push("引用发生变化但没有新对象，已改为导出全量包".into());
        kind = Kind::Full;
        baseline.clear();
        payload = package::payload_name(spec.project, kind, seq, Some(&series));
        staged = staging.path().join(&payload);
        created = bundle::create(g, mirror, &staged, &full_revs)?;
    }
    if !created {
        return invalid("镜像中没有可导出的对象");
    }
    bundle::validate_snapshot(g, mirror, &staged, &refs, &baseline)?;
    g.check_cancelled()?;

    let (size, sha256) = package::digest_file(&staged)?;
    let now = package::now_secs();
    let manifest = Manifest {
        format: package::FORMAT,
        kind,
        project: spec.project.to_string(),
        repo_id: repo_id.clone(),
        mainline: spec.mainline.to_string(),
        series: Some(series.clone()),
        seq,
        created_at: now,
        tool: env!("CARGO_PKG_VERSION").to_string(),
        payload: Payload {
            file: payload.clone(),
            size,
            sha256,
        },
        refs: refs
            .iter()
            .map(|(name, oid)| RefEntry {
                name: name.clone(),
                oid: oid.clone(),
                base: None,
            })
            .collect(),
    };
    let next = IntranetState {
        repo_id,
        series: series.clone(),
        seq,
        kind,
        payload: payload.clone(),
        refs: refs.clone(),
        exported_at: now,
    };
    package::publish(
        staging,
        spec.transfer,
        &manifest,
        &journal_path(mirror),
        &state_path(mirror),
        &next,
    )?;
    if new_series {
        warnings.push("这是新的序号组，外网导入时需要确认引用变化".into());
    }
    g.info(format!("已导出 {payload}"));
    Ok(ExportOutcome::Exported {
        file: payload,
        kind,
        seq,
        series,
        branches: refs.keys().filter(|r| r.starts_with("refs/heads/")).count() as u32,
        tags: refs.keys().filter(|r| r.starts_with("refs/tags/")).count() as u32,
        new_series,
        warnings,
    })
}
