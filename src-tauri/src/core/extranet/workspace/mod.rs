//! 外网工作区：开发仓库上的多个并行工作目录，后端为 git worktree 或 ovnfs checkout。

mod ovnfs;
mod worktree;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::args;
use crate::core::error::{conflict, invalid, Result};
use crate::core::git::{refs, repo, CommitInfo, Git};
use crate::core::ovnfs::Ovnfs;
use crate::core::package::{now_secs, valid_branch};
use crate::core::store::{self, OperationLock};

/// 新分支记录基准分支的配置键：`branch.<name>.offlineSyncBase`。
const BASE_KEY: &str = "offlineSyncBase";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Backend {
    Worktree,
    Ovnfs,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub name: String,
    pub backend: Backend,
    pub path: String,
    pub branch: String,
    pub base: Option<String>,
    /// ovnfs checkout 名称与实例 ID（只删除自己创建的那个实例）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout_id: Option<String>,
    pub created_at: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Records {
    workspaces: Vec<Record>,
}

/// 工作区所在环境。
pub struct Ctx<'a> {
    pub dev: &'a Path,
    pub root: &'a Path,
    pub project: &'a str,
    pub mainline: &'a str,
    pub ovnfs: Option<&'a Ovnfs>,
}

impl Ctx<'_> {
    fn ovnfs(&self) -> Result<&Ovnfs> {
        self.ovnfs.map_or_else(
            || invalid("未检测到可用的 ovnfs，无法操作 ovnfs 工作区"),
            Ok,
        )
    }
}

fn records_path(g: &Git, dev: &Path) -> Result<PathBuf> {
    Ok(repo::common_dir(g, dev)?
        .join("offline-sync")
        .join("workspaces.json"))
}

fn load(g: &Git, dev: &Path) -> Result<Vec<Record>> {
    Ok(store::read_json_opt::<Records>(&records_path(g, dev)?)?
        .unwrap_or_default()
        .workspaces)
}

fn save(g: &Git, dev: &Path, list: Vec<Record>) -> Result<()> {
    store::write_json(&records_path(g, dev)?, &Records { workspaces: list })
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && !name.starts_with(['.', '-'])
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

pub fn base_of(g: &Git, dev: &Path, branch: &str) -> Option<String> {
    repo::config_get(g, dev, &format!("branch.{branch}.{BASE_KEY}"))
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub name: String,
    pub backend: Backend,
    pub path: String,
    /// 开发仓库的主工作树，不可删除。
    pub main: bool,
    /// 记录的分支；主工作树为当前分支。
    pub branch: Option<String>,
    /// 目录中实际检出的分支（与记录不同说明用户切换过）。
    pub current_branch: Option<String>,
    pub base: Option<String>,
    /// 目录已丢失。
    pub stale: bool,
    /// 未提交修改（`status --porcelain` 行，最多 50 条）。
    pub changes: Vec<String>,
    pub change_count: u32,
    pub head: Option<CommitInfo>,
    /// 相对 `origin/<基准>` 的新提交数。
    pub ahead: Option<u32>,
    /// ovnfs：尚未收回到开发仓库的提交数。
    pub unharvested: Option<u32>,
    /// ovnfs：开发仓库中的同名分支有工作区没有的提交。
    pub diverged: bool,
}

fn base_ref(base: Option<&str>, mainline: &str) -> String {
    format!("refs/remotes/origin/{}", base.unwrap_or(mainline))
}

fn fill_dir_status(g: &Git, s: &mut WorkspaceStatus, mainline: &str) {
    let dir = Path::new(&s.path);
    s.current_branch = repo::current_branch(g, dir);
    let changes = repo::worktree_changes(g, dir).unwrap_or_default();
    s.change_count = changes.len() as u32;
    s.changes = changes.into_iter().take(50).collect();
    s.head = repo::last_commit(g, dir, "HEAD");
    let base = base_ref(s.base.as_deref(), mainline);
    if repo::rev_exists(g, dir, &base) {
        s.ahead = repo::count_commits(g, dir, &format!("{base}..HEAD")).ok();
    }
}

/// 列出主工作树与全部记录的工作区。
pub fn list(g: &Git, ctx: &Ctx) -> Result<Vec<WorkspaceStatus>> {
    let checkouts = ctx.ovnfs.map(|o| o.list()).transpose()?;
    let current = repo::current_branch(g, ctx.dev);
    let mut main = WorkspaceStatus {
        name: "开发仓库".into(),
        backend: Backend::Worktree,
        path: ctx.dev.display().to_string(),
        main: true,
        base: current.as_deref().and_then(|b| base_of(g, ctx.dev, b)),
        branch: current,
        current_branch: None,
        stale: false,
        changes: vec![],
        change_count: 0,
        head: None,
        ahead: None,
        unharvested: None,
        diverged: false,
    };
    fill_dir_status(g, &mut main, ctx.mainline);
    let mut out = vec![main];
    for r in load(g, ctx.dev)? {
        let mut s = WorkspaceStatus {
            name: r.name.clone(),
            backend: r.backend,
            path: r.path.clone(),
            main: false,
            branch: Some(r.branch.clone()),
            current_branch: None,
            base: r.base.clone(),
            stale: false,
            changes: vec![],
            change_count: 0,
            head: None,
            ahead: None,
            unharvested: None,
            diverged: false,
        };
        s.stale = match r.backend {
            Backend::Worktree => !worktree::alive(g, ctx.dev, &r),
            // 未检测到 ovnfs 时无法判断，按目录是否可读处理。
            Backend::Ovnfs => match &checkouts {
                Some(list) => !ovnfs::alive(list, &r),
                None => !Path::new(&r.path).is_dir(),
            },
        };
        if !s.stale {
            fill_dir_status(g, &mut s, ctx.mainline);
            if r.backend == Backend::Ovnfs {
                let (n, diverged) = ovnfs::unharvested(g, ctx.dev, &r)?;
                s.unharvested = Some(n);
                s.diverged = diverged;
            }
        }
        out.push(s);
    }
    Ok(out)
}

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "mode")]
pub enum BranchChoice {
    /// 从 `origin/<base>` 新建分支。
    New { branch: String, base: String },
    /// 使用开发仓库已有的本地分支。
    Existing { branch: String },
}

#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspace {
    pub name: String,
    pub backend: Backend,
    pub branch: BranchChoice,
}

/// 分支被哪个工作区占用（主工作树、其他 worktree、ovnfs 工作区）。
fn occupant(g: &Git, ctx: &Ctx, records: &[Record], branch: &str) -> Result<Option<String>> {
    if let Some(path) = refs::branch_heads(g, ctx.dev, branch)?.1 {
        return Ok(Some(path));
    }
    Ok(records
        .iter()
        .find(|r| r.backend == Backend::Ovnfs && r.branch == branch)
        .map(|r| format!("ovnfs 工作区 {}", r.name)))
}

pub fn create(g: &Git, ctx: &Ctx, req: &CreateWorkspace) -> Result<WorkspaceStatus> {
    if !valid_name(&req.name) {
        return invalid("工作区名称只能包含小写字母、数字、“.”、“_”、“-”，且不能以“.”或“-”开头");
    }
    let _lock = OperationLock::acquire(ctx.dev)?;
    let mut records = load(g, ctx.dev)?;
    if records.iter().any(|r| r.name == req.name) {
        return conflict(format!("工作区名称 {} 已被使用", req.name));
    }
    let (branch, base, start) = match &req.branch {
        BranchChoice::New { branch, base } => {
            if !valid_branch(branch) {
                return invalid("分支名无效");
            }
            if repo::rev_exists(g, ctx.dev, &format!("refs/heads/{branch}")) {
                return conflict(format!("分支 {branch} 已存在，请选择“使用已有分支”"));
            }
            let start = repo::rev_parse(g, ctx.dev, &format!("refs/remotes/origin/{base}"))
                .map_err(|_| {
                    crate::core::error::SyncError::Invalid(format!("镜像中没有基准分支 {base}"))
                })?;
            (branch.clone(), Some(base.clone()), Some(start))
        }
        BranchChoice::Existing { branch } => {
            if !repo::rev_exists(g, ctx.dev, &format!("refs/heads/{branch}")) {
                return invalid(format!("开发仓库中没有分支 {branch}"));
            }
            (branch.clone(), base_of(g, ctx.dev, branch), None)
        }
    };
    if let Some(who) = occupant(g, ctx, &records, &branch)? {
        return conflict(format!("分支 {branch} 正被 {who} 使用"));
    }
    let record = match req.backend {
        Backend::Worktree => worktree::create(g, ctx, &req.name, &branch, start.as_deref())?,
        Backend::Ovnfs => ovnfs::create(g, ctx, &req.name, &branch, start.as_deref())?,
    };
    if let Some(base) = &base {
        g.run(
            ctx.dev,
            args!["config", format!("branch.{branch}.{BASE_KEY}"), base],
        )?;
    }
    let record = Record {
        base,
        created_at: now_secs(),
        ..record
    };
    records.push(record.clone());
    save(g, ctx.dev, records)?;
    g.info(format!("已创建工作区 {}：{}", record.name, record.path));
    list(g, ctx)?
        .into_iter()
        .find(|s| s.name == record.name && !s.main)
        .map_or_else(|| invalid("工作区创建后无法读取状态"), Ok)
}

fn find(records: &[Record], name: &str) -> Result<Record> {
    records
        .iter()
        .find(|r| r.name == name)
        .cloned()
        .map_or_else(|| invalid(format!("没有名为 {name} 的工作区")), Ok)
}

/// 刷新基线：让 ovnfs 工作区的 `origin/*` 与标签和开发仓库一致。worktree 共享引用，无需刷新。
pub fn refresh(g: &Git, ctx: &Ctx, name: &str) -> Result<()> {
    let r = find(&load(g, ctx.dev)?, name)?;
    match r.backend {
        Backend::Worktree => Ok(()),
        Backend::Ovnfs => ovnfs::refresh(g, ctx.dev, &r),
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HarvestOutcome {
    pub branch: String,
    pub old: Option<String>,
    pub new: String,
    pub commits: u32,
    /// 工作区里未提交的修改不会被收回。
    pub uncommitted: u32,
}

/// 收回 ovnfs 工作区分支的提交到开发仓库同名分支。
pub fn harvest(g: &Git, ctx: &Ctx, name: &str) -> Result<HarvestOutcome> {
    let _lock = OperationLock::acquire(ctx.dev)?;
    let r = find(&load(g, ctx.dev)?, name)?;
    if r.backend != Backend::Ovnfs {
        return invalid("worktree 工作区与开发仓库共享分支，无需收回");
    }
    ovnfs::harvest(g, ctx.dev, &r)
}

/// 删除工作区，保留分支。有未提交修改或未收回提交时需要 `confirmed`。
pub fn remove(g: &Git, ctx: &Ctx, name: &str, confirmed: bool) -> Result<()> {
    let _lock = OperationLock::acquire(ctx.dev)?;
    let mut records = load(g, ctx.dev)?;
    let r = find(&records, name)?;
    let status = list(g, ctx)?
        .into_iter()
        .find(|s| !s.main && s.name == name)
        .map_or_else(|| invalid("工作区状态不可用"), Ok)?;
    if !status.stale && !confirmed {
        let mut lost = Vec::new();
        if status.change_count > 0 {
            lost.push(format!("{} 个未提交的修改", status.change_count));
        }
        if let Some(n) = status.unharvested.filter(|n| *n > 0) {
            lost.push(format!("{n} 个未收回的提交"));
        }
        if !lost.is_empty() {
            return conflict(format!(
                "工作区 {name} 有{}，删除后会丢失，请确认后再删除",
                lost.join("和")
            ));
        }
    }
    match r.backend {
        Backend::Worktree => worktree::remove(g, ctx.dev, &r, status.stale)?,
        Backend::Ovnfs if status.stale => {}
        Backend::Ovnfs => ovnfs::remove(g, ctx, &r, confirmed)?,
    }
    records.retain(|x| x.name != name);
    save(g, ctx.dev, records)?;
    g.info(format!(
        "已删除工作区 {name}，分支 {} 保留在开发仓库",
        r.branch
    ));
    Ok(())
}

/// 记录了 ovnfs 工作区的分支（回传导出用来标记未收回）。
pub fn records(g: &Git, dev: &Path) -> Result<Vec<Record>> {
    load(g, dev)
}

pub use ovnfs::unharvested;

#[cfg(test)]
mod tests {
    use super::valid_name;

    #[test]
    fn validates_names() {
        for ok in ["a", "login-2", "fix.ui_x"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "A", "-a", ".a", "a b", "a/b", "中文"] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
