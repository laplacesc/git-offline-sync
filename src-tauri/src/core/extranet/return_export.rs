//! 回传导出：把开发仓库中本地分支的新提交打成回传包。

use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use super::dev_repo;
use super::mirror_import::{require_mirror, state_path};
use super::workspace;
use crate::args;
use crate::core::error::{invalid, Result};
use crate::core::git::{bundle, repo, CommitInfo, Git};
use crate::core::ovnfs::Ovnfs;
use crate::core::package::{self, Kind, Manifest, Payload, RefEntry};
use crate::core::store::OperationLock;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReturnBranch {
    pub branch: String,
    pub base: String,
    pub base_source: workspace::BaseSource,
    /// 不在任何 `origin/*` 中的提交数。
    pub commits: u32,
    pub head: Option<CommitInfo>,
    /// 使用该分支的工作区。
    pub workspace: Option<String>,
    /// ovnfs 工作区里还有尚未收回的提交。
    pub unharvested: u32,
    /// 要收回的工作区；外部 checkout 按 ID 定位。
    pub harvest_target: Option<workspace::WorkspaceRef>,
}

fn journal_path(mirror: &Path) -> PathBuf {
    mirror.join("offline-sync").join("back-pending.json")
}

fn new_commits(g: &Git, dev: &Path, branch: &str) -> Result<u32> {
    Ok(g.query(
        dev,
        args![
            "rev-list",
            "--count",
            format!("refs/heads/{branch}"),
            "--not",
            "--remotes=origin"
        ],
    )?
    .trim()
    .parse()
    .unwrap_or(0))
}

/// 有新提交或尚未收回的分支；`all` 也包含其他本地分支。
pub fn branches(
    g: &Git,
    dev: &Path,
    mainline: &str,
    ovnfs: Option<&Ovnfs>,
    all: bool,
) -> Result<Vec<ReturnBranch>> {
    let targets = workspace::ovnfs_targets(g, dev, ovnfs)?;
    let records = workspace::records(g, dev)?;
    let bases = workspace::BaseResolver::new(g, &records, mainline);
    let worktrees = workspace::external_worktree_branches(g, dev, &records)?;
    let main_branch = repo::current_branch(g, dev);
    let mut out = Vec::new();
    // 开发仓库的本地分支，加上只存在于 ovnfs checkout 中的分支（尚未收回过）。
    let mut names: std::collections::BTreeMap<String, bool> =
        repo::list_refs(g, dev, &["refs/heads"])?
            .into_keys()
            .map(|r| (r["refs/heads/".len()..].to_string(), true))
            .collect();
    for branch in targets.iter().filter_map(|t| t.branch.as_ref()) {
        if !names.contains_key(branch) {
            names.insert(branch.clone(), false);
        }
    }
    for (branch, local) in names {
        let name = format!("refs/heads/{branch}");
        let mut target = None;
        let mut unharvested = 0;
        for t in targets
            .iter()
            .filter(|t| t.branch.as_deref() == Some(branch.as_str()))
        {
            target = target.or(Some(t));
            let count = workspace::unharvested(g, dev, t)?.map_or(0, |(n, _)| n);
            if count > 0 {
                target = Some(t);
                unharvested = count;
                break;
            }
        }
        let commits = if local {
            new_commits(g, dev, &branch)?
        } else {
            0
        };
        if !(all && local || commits > 0 || unharvested > 0) {
            continue;
        }
        let harvest_target = target.filter(|_| unharvested > 0).map(|t| {
            if t.external {
                workspace::WorkspaceRef::External {
                    checkout_id: t.id.clone(),
                }
            } else {
                workspace::WorkspaceRef::Recorded {
                    name: t.name.clone(),
                }
            }
        });
        let workspace = target
            .map(|t| t.name.clone())
            .or_else(|| {
                records
                    .iter()
                    .find(|r| r.branch == branch)
                    .map(|r| r.name.clone())
            })
            .or_else(|| bases.workspace_of(&branch).map(str::to_string))
            .or_else(|| {
                worktrees
                    .iter()
                    .find(|(b, _)| *b == branch)
                    .map(|(_, name)| name.clone())
            })
            .or_else(|| {
                (main_branch.as_deref() == Some(branch.as_str())).then(|| "开发仓库".to_string())
            });
        let (base, base_source) = bases.resolve(g, dev, &branch);
        out.push(ReturnBranch {
            base,
            base_source,
            head: if local {
                repo::last_commit(g, dev, &name)
            } else {
                None
            },
            branch,
            commits,
            workspace,
            unharvested,
            harvest_target,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReturnExport {
    pub file: String,
    pub seq: u32,
    pub branches: Vec<String>,
    pub commits: u32,
    pub warnings: Vec<String>,
}

pub struct ReturnSpec<'a> {
    pub project: &'a str,
    pub mirror: &'a Path,
    pub dev: &'a Path,
    pub transfer: &'a Path,
    pub branches: &'a [String],
}

/// 导出选中的分支。只包含不在 `origin/*` 中的提交。
pub fn export(g: &Git, spec: &ReturnSpec) -> Result<ReturnExport> {
    if spec.branches.is_empty() {
        return invalid("请至少选择一个分支");
    }
    let mut state = require_mirror(g, spec.mirror)?;
    dev_repo::validate(g, spec.dev, spec.mirror)?;
    let _lock = OperationLock::acquire(spec.mirror)?;
    if let Some(done) = package::recover(&journal_path(spec.mirror))? {
        g.info(format!("已完成上次中断的回传导出：{done}"));
        state = require_mirror(g, spec.mirror)?;
    }
    let mut warnings: Vec<String> = repo::dirty_worktrees(g, spec.dev)
        .into_iter()
        .map(|w| format!("{} 有未提交的修改，这些修改不会被导出", w.path))
        .collect();
    let records = workspace::records(g, spec.dev)?;
    let bases = workspace::BaseResolver::new(g, &records, &state.mainline);
    let mut refs = Vec::new();
    let mut pins = Vec::new();
    let mut total = 0;
    for branch in spec.branches {
        if !package::valid_branch(branch) {
            return invalid(format!("分支名无效：{branch}"));
        }
        let name = format!("refs/heads/{branch}");
        let oid = repo::rev_parse(g, spec.dev, &name)?;
        let commits = new_commits(g, spec.dev, branch)?;
        if commits == 0 {
            return invalid(format!("{branch} 没有需要回传的新提交"));
        }
        total += commits;
        let (base, source) = bases.resolve(g, spec.dev, branch);
        match source {
            workspace::BaseSource::Workspace => pins.push((branch, base.clone())),
            workspace::BaseSource::Mainline => {
                warnings.push(format!("{branch} 未找到基准，已按主线 {base} 记录"))
            }
            _ => {}
        }
        if !repo::rev_exists(g, spec.dev, &format!("refs/remotes/origin/{base}")) {
            warnings.push(format!("{branch} 的基准分支 {base} 已不在镜像中"));
        }
        refs.push(RefEntry {
            name,
            oid,
            base: Some(base),
        });
    }
    g.check_cancelled()?;

    let seq = state.back_seq + 1;
    let staging = package::staging_dir(spec.transfer)?;
    let payload = package::payload_name(spec.project, Kind::Back, seq, None);
    let staged = staging.path().join(&payload);
    let mut revs: Vec<String> = refs.iter().map(|r| r.name.clone()).collect();
    revs.extend(["--not".to_string(), "--remotes=origin".to_string()]);
    if !bundle::create(g, spec.dev, &staged, &revs)? {
        return invalid("选中的分支没有需要回传的新提交");
    }
    let wanted = refs
        .iter()
        .map(|r| (r.name.clone(), r.oid.clone()))
        .collect();
    bundle::validate_snapshot(g, spec.dev, &staged, &wanted, &[])?;
    g.check_cancelled()?;

    let (size, sha256) = package::digest_file(&staged)?;
    let manifest = Manifest {
        format: package::FORMAT,
        kind: Kind::Back,
        project: spec.project.to_string(),
        repo_id: state.repo_id.clone(),
        mainline: state.mainline.clone(),
        series: None,
        seq,
        created_at: package::now_secs(),
        tool: env!("CARGO_PKG_VERSION").to_string(),
        payload: Payload {
            file: payload.clone(),
            size,
            sha256,
        },
        refs,
    };
    state.back_seq = seq;
    package::publish(
        staging,
        spec.transfer,
        &manifest,
        &journal_path(spec.mirror),
        &state_path(spec.mirror),
        &state,
    )?;
    g.info(format!("已导出回传包 {payload}"));
    // 发布成功后固化从工作区推断的基准；失败只提醒，包已发布。
    for (branch, base) in pins {
        if let Err(e) = workspace::pin_base(g, spec.dev, branch, &base) {
            warnings.push(format!("无法记录 {branch} 的基准 {base}：{e}"));
        }
    }
    Ok(ReturnExport {
        file: payload,
        seq,
        branches: spec.branches.to_vec(),
        commits: total,
        warnings,
    })
}
