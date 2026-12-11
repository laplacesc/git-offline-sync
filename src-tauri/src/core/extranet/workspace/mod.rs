//! 外网工作区：开发仓库上的多个并行工作目录，后端为 git worktree 或 ovnfs checkout。

mod ovnfs;
mod worktree;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::args;
use crate::core::error::{conflict, invalid, Result};
use crate::core::git::{refs, repo, CommitInfo, Git};
use crate::core::ovnfs::{Checkout, Ovnfs};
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

/// 分支基准的来源。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BaseSource {
    /// `branch.<b>.offlineSyncBase`。
    Recorded,
    /// 指向 `origin/<分支>` 的上游。
    Upstream,
    /// 检出该分支的记录工作区的基准。
    Workspace,
    /// 以上都没有，按主线推断。
    Mainline,
}

/// 显式基准：应用记录的基准 → 指向 `origin/<分支>` 的上游。
fn explicit_base(g: &Git, dev: &Path, branch: &str) -> Option<(String, BaseSource)> {
    if let Some(b) = repo::config_get(g, dev, &format!("branch.{branch}.{BASE_KEY}")) {
        return Some((b, BaseSource::Recorded));
    }
    (repo::config_get(g, dev, &format!("branch.{branch}.remote")).as_deref() == Some("origin"))
        .then(|| repo::config_get(g, dev, &format!("branch.{branch}.merge")))
        .flatten()
        .and_then(|m| m.strip_prefix("refs/heads/").map(str::to_string))
        .map(|b| (b, BaseSource::Upstream))
}

/// 把基准固化为 `branch.<b>.offlineSyncBase`。
pub fn pin_base(g: &Git, dev: &Path, branch: &str, base: &str) -> Result<()> {
    g.run(
        dev,
        args!["config", format!("branch.{branch}.{BASE_KEY}"), base],
    )?;
    Ok(())
}

/// 统一的分支基准解析：记录的基准 → 上游 → 所在记录工作区的基准 → 主线。
/// 构造时读取一次每个记录工作区当前检出的分支。
pub struct BaseResolver {
    mainline: String,
    /// 当前检出的分支 → 检出它的记录工作区（名称、记录的基准）。
    checked_out: std::collections::HashMap<String, Vec<(String, Option<String>)>>,
}

impl BaseResolver {
    pub fn new(g: &Git, records: &[Record], mainline: &str) -> Self {
        let mut checked_out = std::collections::HashMap::<String, Vec<_>>::new();
        for r in records {
            if let Some(b) = repo::current_branch(g, Path::new(&r.path)) {
                checked_out
                    .entry(b)
                    .or_default()
                    .push((r.name.clone(), r.base.clone()));
            }
        }
        Self {
            mainline: mainline.to_string(),
            checked_out,
        }
    }

    pub fn resolve(&self, g: &Git, dev: &Path, branch: &str) -> (String, BaseSource) {
        explicit_base(g, dev, branch)
            .or_else(|| {
                self.workspace_base(branch)
                    .map(|b| (b, BaseSource::Workspace))
            })
            .unwrap_or_else(|| (self.mainline.clone(), BaseSource::Mainline))
    }

    /// 检出该分支的记录工作区的基准；多个工作区基准不一致时不采用。
    fn workspace_base(&self, branch: &str) -> Option<String> {
        let mut bases = self
            .checked_out
            .get(branch)?
            .iter()
            .filter_map(|(_, b)| b.as_deref());
        let first = bases.next()?;
        bases.all(|b| b == first).then(|| first.to_string())
    }

    /// 当前检出该分支的记录工作区名称。
    pub fn workspace_of(&self, branch: &str) -> Option<&str> {
        self.checked_out
            .get(branch)
            .and_then(|v| v.first())
            .map(|(name, _)| name.as_str())
    }
}

/// 列表项的来源。
#[derive(Debug, Clone, Copy, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceKind {
    /// 开发仓库的主工作树，不可删除。
    Main,
    /// 应用创建并记录的工作区。
    Recorded,
    /// 应用外创建的工作目录（开发仓库的 ovnfs checkout 或 git worktree）：不能在应用中删除。
    External,
}

/// 工作区命令的操作对象：记录的工作区按名称，外部 checkout 按 ovnfs ID。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkspaceRef {
    Recorded { name: String },
    External { checkout_id: String },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub name: String,
    pub kind: WorkspaceKind,
    pub backend: Backend,
    pub path: String,
    /// ovnfs checkout ID（ovnfs 工作区与外部 checkout）。
    pub checkout_id: Option<String>,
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

fn blank(name: String, kind: WorkspaceKind, backend: Backend, path: String) -> WorkspaceStatus {
    WorkspaceStatus {
        name,
        kind,
        backend,
        path,
        checkout_id: None,
        branch: None,
        current_branch: None,
        base: None,
        stale: false,
        changes: vec![],
        change_count: 0,
        head: None,
        ahead: None,
        unharvested: None,
        diverged: false,
    }
}

fn ovnfs_list(ctx: &Ctx) -> Result<Vec<Checkout>> {
    Ok(ctx.ovnfs.map(|o| o.list()).transpose()?.unwrap_or_default())
}

/// 外部 checkout：源目录为开发仓库、不是应用创建、目录仍在。
fn externals<'a>(dev: &Path, records: &[Record], list: &'a [Checkout]) -> Vec<&'a Checkout> {
    list.iter()
        .filter(|c| {
            c.git
                && !records
                    .iter()
                    .any(|r| r.checkout_id.as_deref() == Some(c.id.as_str()))
                && Path::new(&c.path).is_dir()
                && repo::same_dir(Path::new(&c.source), dev)
        })
        .collect()
}

/// 外部 worktree：开发仓库登记、不是主工作树、不可清理、也不是应用记录的那个目录。
fn external_worktrees(g: &Git, dev: &Path, records: &[Record]) -> Result<Vec<repo::Worktree>> {
    Ok(repo::list_worktrees(g, dev)?
        .into_iter()
        .filter(|w| {
            !w.main
                && !w.bare
                && !w.prunable
                && !records.iter().any(|r| {
                    r.backend == Backend::Worktree
                        && repo::same_dir(Path::new(&r.path), Path::new(&w.path))
                })
        })
        .collect())
}

fn dir_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

fn fill_unharvested(g: &Git, ctx: &Ctx, s: &mut WorkspaceStatus, t: &Target) -> Result<()> {
    if let Some((n, diverged)) = ovnfs::unharvested(g, ctx.dev, t)? {
        s.unharvested = Some(n);
        s.diverged = diverged;
    }
    Ok(())
}

/// 列出主工作树、全部记录的工作区、外部 git worktree 与外部 ovnfs checkout。
pub fn list(g: &Git, ctx: &Ctx) -> Result<Vec<WorkspaceStatus>> {
    let checkouts = ctx.ovnfs.map(|o| o.list()).transpose()?;
    let records = load(g, ctx.dev)?;
    let bases = BaseResolver::new(g, &records, ctx.mainline);
    let current = repo::current_branch(g, ctx.dev);
    let mut main = blank(
        "开发仓库".into(),
        WorkspaceKind::Main,
        Backend::Worktree,
        ctx.dev.display().to_string(),
    );
    main.base = current
        .as_deref()
        .map(|b| bases.resolve(g, ctx.dev, b))
        .filter(|(_, src)| *src != BaseSource::Mainline)
        .map(|(b, _)| b);
    main.branch = current;
    fill_dir_status(g, &mut main, ctx.mainline);
    let mut out = vec![main];
    for r in &records {
        let mut s = blank(
            r.name.clone(),
            WorkspaceKind::Recorded,
            r.backend,
            r.path.clone(),
        );
        s.checkout_id = r.checkout_id.clone();
        s.branch = Some(r.branch.clone());
        s.base = r.base.clone();
        s.stale = match r.backend {
            Backend::Worktree => !worktree::alive(g, ctx.dev, r),
            // 未检测到 ovnfs 时无法判断，按目录是否可读处理。
            Backend::Ovnfs => match &checkouts {
                Some(list) => !ovnfs::alive(list, r),
                None => !Path::new(&r.path).is_dir(),
            },
        };
        if !s.stale {
            fill_dir_status(g, &mut s, ctx.mainline);
            if r.backend == Backend::Ovnfs {
                fill_unharvested(g, ctx, &mut s, &Target::recorded(g, r))?;
            }
        }
        out.push(s);
    }
    for w in external_worktrees(g, ctx.dev, &records)? {
        let mut s = blank(
            dir_name(&w.path),
            WorkspaceKind::External,
            Backend::Worktree,
            w.path.clone(),
        );
        s.base = w.branch.as_deref().map(|b| bases.resolve(g, ctx.dev, b).0);
        s.branch = w.branch;
        fill_dir_status(g, &mut s, ctx.mainline);
        if s.branch.is_none() {
            // 分离 HEAD：没有可比较的基准。
            s.ahead = None;
        }
        out.push(s);
    }
    for c in externals(ctx.dev, &records, checkouts.as_deref().unwrap_or_default()) {
        let t = Target::external(g, c);
        let mut s = blank(
            c.name.clone(),
            WorkspaceKind::External,
            Backend::Ovnfs,
            c.path.clone(),
        );
        s.checkout_id = Some(c.id.clone());
        s.branch = t.branch.clone();
        fill_dir_status(g, &mut s, ctx.mainline);
        fill_unharvested(g, ctx, &mut s, &t)?;
        out.push(s);
    }
    Ok(out)
}

/// 记录的 ovnfs 工作区与外部 checkout（回传导出用来标记未收回）。
pub fn ovnfs_targets(g: &Git, dev: &Path, tool: Option<&Ovnfs>) -> Result<Vec<Target>> {
    let Some(tool) = tool else {
        return Ok(vec![]);
    };
    let list = tool.list()?;
    let records = load(g, dev)?;
    let mut out: Vec<Target> = records
        .iter()
        .filter(|r| r.backend == Backend::Ovnfs && ovnfs::alive(&list, r))
        .map(|r| Target::recorded(g, r))
        .collect();
    out.extend(
        externals(dev, &records, &list)
            .into_iter()
            .map(|c| Target::external(g, c)),
    );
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

/// 分支被哪个工作区占用（主工作树、其他 worktree、ovnfs 工作区、外部 checkout）。
/// ovnfs 工作区记录的分支和 checkout 当前检出的分支都算占用；`skip` 排除指定名称的工作区。
fn occupant(
    g: &Git,
    ctx: &Ctx,
    records: &[Record],
    branch: &str,
    skip: Option<&str>,
) -> Result<Option<String>> {
    if let Some(path) = refs::branch_heads(g, ctx.dev, branch)?.1 {
        return Ok(Some(path));
    }
    if let Some(r) = records.iter().find(|r| {
        r.backend == Backend::Ovnfs
            && Some(r.name.as_str()) != skip
            && (r.branch == branch
                || repo::current_branch(g, Path::new(&r.path)).as_deref() == Some(branch))
    }) {
        return Ok(Some(format!("ovnfs 工作区 {}", r.name)));
    }
    let list = ovnfs_list(ctx)?;
    Ok(externals(ctx.dev, records, &list)
        .into_iter()
        .find(|c| repo::current_branch(g, Path::new(&c.path)).as_deref() == Some(branch))
        .map(|c| format!("外部 ovnfs checkout {}（{}）", c.name, c.path)))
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
            (
                branch.clone(),
                explicit_base(g, ctx.dev, branch).map(|(b, _)| b),
                None,
            )
        }
    };
    if let Some(who) = occupant(g, ctx, &records, &branch, None)? {
        return conflict(format!("分支 {branch} 正被 {who} 使用"));
    }
    let record = match req.backend {
        Backend::Worktree => worktree::create(g, ctx, &req.name, &branch, start.as_deref())?,
        Backend::Ovnfs => ovnfs::create(g, ctx, &req.name, &branch, start.as_deref())?,
    };
    if let Some(base) = &base {
        pin_base(g, ctx.dev, &branch, base)?;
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
        .find(|s| s.kind == WorkspaceKind::Recorded && s.name == record.name)
        .map_or_else(|| invalid("工作区创建后无法读取状态"), Ok)
}

fn find(records: &[Record], name: &str) -> Result<Record> {
    records
        .iter()
        .find(|r| r.name == name)
        .cloned()
        .map_or_else(|| invalid(format!("没有名为 {name} 的工作区")), Ok)
}

/// 按 ID 重新找到外部 checkout，并核对它仍属于本开发仓库。
fn external_target(g: &Git, ctx: &Ctx, records: &[Record], id: &str) -> Result<Target> {
    let list = ovnfs_list(ctx)?;
    externals(ctx.dev, records, &list)
        .into_iter()
        .find(|c| c.id == id)
        .map(|c| Target::external(g, c))
        .map_or_else(
            || invalid("外部 checkout 已不存在或不属于本开发仓库，请刷新列表"),
            Ok,
        )
}

/// ovnfs 操作对象；worktree 工作区返回 `None`。
fn ovnfs_target(g: &Git, ctx: &Ctx, which: &WorkspaceRef) -> Result<Option<Target>> {
    let records = load(g, ctx.dev)?;
    match which {
        WorkspaceRef::Recorded { name } => {
            let r = find(&records, name)?;
            Ok((r.backend == Backend::Ovnfs).then(|| Target::recorded(g, &r)))
        }
        WorkspaceRef::External { checkout_id } => {
            external_target(g, ctx, &records, checkout_id).map(Some)
        }
    }
}

/// 刷新基线：让 ovnfs 工作区或外部 checkout 的 `origin/*` 与标签和开发仓库一致。
/// worktree 共享引用，无需刷新。
pub fn refresh(g: &Git, ctx: &Ctx, which: &WorkspaceRef) -> Result<()> {
    match ovnfs_target(g, ctx, which)? {
        Some(t) => ovnfs::refresh(g, ctx.dev, &t),
        None => Ok(()),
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
    /// 工作区改名后随本次收回删除的旧分支。
    pub retired: Option<String>,
    /// 工作区改名后旧分支被保留的原因。
    pub kept_reason: Option<String>,
}

/// 收回 ovnfs 工作区或外部 checkout 当前分支的提交到开发仓库同名分支。
pub fn harvest(
    g: &Git,
    ctx: &Ctx,
    which: &WorkspaceRef,
    expected_branch: Option<&str>,
) -> Result<HarvestOutcome> {
    let _lock = OperationLock::acquire(ctx.dev)?;
    let Some(t) = ovnfs_target(g, ctx, which)? else {
        return invalid("worktree 工作区与开发仓库共享分支，无需收回");
    };
    if expected_branch.is_some_and(|branch| t.branch.as_deref() != Some(branch)) {
        return crate::core::error::stale("工作区分支已变化，请刷新后再收回");
    }
    // 工作区在 checkout 中改了分支名：收回后更新记录，并尽量删除开发仓库里的旧分支。
    let renamed = match (&t.recorded_branch, &t.branch) {
        (Some(old), Some(cur)) if old != cur => Some(old.clone()),
        _ => None,
    };
    let mut kept = None;
    let mut retire = None;
    if let Some(old) = &renamed {
        if let Some(oid) = repo::resolve(g, ctx.dev, &format!("refs/heads/{old}")) {
            let records = load(g, ctx.dev)?;
            match occupant(g, ctx, &records, old, Some(&t.name))? {
                Some(who) => kept = Some(format!("{old} 正被 {who} 使用")),
                None => {
                    retire = Some(ovnfs::Retire {
                        branch: old.clone(),
                        oid,
                    })
                }
            }
        }
    }
    let mut out = ovnfs::harvest(g, ctx.dev, &t, retire.as_ref())?;
    if out.kept_reason.is_none() {
        out.kept_reason = kept;
    }
    if let Some(old) = renamed {
        let mut records = load(g, ctx.dev)?;
        let r = records
            .iter_mut()
            .find(|r| r.name == t.name)
            .map_or_else(|| invalid("工作区记录已不存在"), Ok)?;
        r.branch = out.branch.clone();
        let new_key = format!("branch.{}.{BASE_KEY}", out.branch);
        let old_key = format!("branch.{old}.{BASE_KEY}");
        if repo::config_get(g, ctx.dev, &new_key).is_none() {
            if let Some(base) = r
                .base
                .clone()
                .or_else(|| repo::config_get(g, ctx.dev, &old_key))
            {
                g.run(ctx.dev, args!["config", &new_key, base])?;
            }
        }
        if out.retired.is_some() && repo::config_get(g, ctx.dev, &old_key).is_some() {
            let _ = g.query(ctx.dev, args!["config", "--unset", &old_key]);
        }
        save(g, ctx.dev, records)?;
        g.info(match (&out.retired, &out.kept_reason) {
            (Some(_), _) => format!(
                "工作区 {} 的分支已改为 {}，已删除旧分支 {old}",
                t.name, out.branch
            ),
            (None, Some(why)) => format!(
                "工作区 {} 的分支已改为 {}，保留旧分支 {old}：{why}",
                t.name, out.branch
            ),
            (None, None) => format!("工作区 {} 的分支已改为 {}", t.name, out.branch),
        });
    }
    Ok(out)
}

/// 删除工作区，保留分支。有未提交修改或未收回提交时需要 `confirmed`。
pub fn remove(g: &Git, ctx: &Ctx, which: &WorkspaceRef, confirmed: bool) -> Result<()> {
    let WorkspaceRef::Recorded { name } = which else {
        return invalid("外部 checkout 不由本应用管理，不能在这里删除");
    };
    let _lock = OperationLock::acquire(ctx.dev)?;
    let mut records = load(g, ctx.dev)?;
    let r = find(&records, name)?;
    let status = list(g, ctx)?
        .into_iter()
        .find(|s| s.kind == WorkspaceKind::Recorded && &s.name == name)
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
    records.retain(|x| &x.name != name);
    save(g, ctx.dev, records)?;
    g.info(format!(
        "已删除工作区 {name}，分支 {} 保留在开发仓库",
        r.branch
    ));
    Ok(())
}

pub fn records(g: &Git, dev: &Path) -> Result<Vec<Record>> {
    load(g, dev)
}

/// 工作区目录：记录的工作区、外部 worktree 与外部 checkout（打开目录时的允许范围）。
pub fn dirs(g: &Git, dev: &Path, tool: Option<&Ovnfs>) -> Result<Vec<PathBuf>> {
    if !repo::is_repo(g, dev) {
        return Ok(vec![]);
    }
    let records = load(g, dev)?;
    let mut out: Vec<PathBuf> = records.iter().map(|r| PathBuf::from(&r.path)).collect();
    out.extend(
        external_worktrees(g, dev, &records)?
            .into_iter()
            .map(|w| PathBuf::from(w.path)),
    );
    if let Some(tool) = tool {
        let list = tool.list()?;
        out.extend(
            externals(dev, &records, &list)
                .into_iter()
                .map(|c| PathBuf::from(&c.path)),
        );
    }
    Ok(out)
}

/// 外部 worktree 检出的分支 → worktree 名称（回传导出显示所属工作区）。
pub fn external_worktree_branches(
    g: &Git,
    dev: &Path,
    records: &[Record],
) -> Result<Vec<(String, String)>> {
    Ok(external_worktrees(g, dev, records)?
        .into_iter()
        .filter_map(|w| w.branch.map(|b| (b, dir_name(&w.path))))
        .collect())
}

pub use ovnfs::{unharvested, Target};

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
