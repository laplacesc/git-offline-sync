//! 外网工作区（dev-workspace）：worktree 与 ovnfs 两种后端。
//! ovnfs 测试在本机检测不到 ovnfs 时打印原因并跳过；创建的 checkout 在测试结束时总会删除。

#[path = "support/lab.rs"]
mod lab;
mod support;

use std::path::{Path, PathBuf};

use git_offline_sync_lib::core::error::SyncError;
use git_offline_sync_lib::core::extranet::return_export;
use git_offline_sync_lib::core::extranet::workspace::{
    self, Backend, BaseResolver, BaseSource, BranchChoice, CreateWorkspace, Ctx, WorkspaceKind,
    WorkspaceRef, WorkspaceStatus,
};
use git_offline_sync_lib::core::ovnfs::{self, Ovnfs};
use git_offline_sync_lib::core::paths;

use lab::Lab;
use support::{commit, git};

struct Env {
    lab: Lab,
    ws_root: PathBuf,
    /// 随机项目名：ovnfs checkout 名称全局唯一，并行运行不会冲突。
    project: String,
    ovnfs: Option<Ovnfs>,
}

impl Env {
    fn new() -> Self {
        Self::build(None)
    }

    fn build(ovnfs: Option<Ovnfs>) -> Self {
        let lab = Lab::ready();
        let ws_root = lab.path("ws");
        Env {
            lab,
            ws_root,
            project: format!("gos-t{}", &uuid::Uuid::new_v4().simple().to_string()[..10]),
            ovnfs,
        }
    }

    /// 带 ovnfs 的环境；不可用时打印原因并返回 None。
    fn with_ovnfs(test: &str) -> Option<Self> {
        match ovnfs::detect(None) {
            (_, Some(o)) => Some(Self::build(Some(o))),
            (status, None) => {
                eprintln!("skip {test}: ovnfs unavailable: {:?}", status.problem);
                None
            }
        }
    }

    fn dev(&self) -> &Path {
        &self.lab.dev
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            dev: &self.lab.dev,
            root: &self.ws_root,
            project: &self.project,
            mainline: "main",
            ovnfs: self.ovnfs.as_ref(),
        }
    }

    fn create(
        &self,
        name: &str,
        backend: Backend,
        branch: BranchChoice,
    ) -> Result<WorkspaceStatus, SyncError> {
        workspace::create(
            &self.lab.g,
            &self.ctx(),
            &CreateWorkspace {
                name: name.into(),
                backend,
                branch,
            },
        )
    }

    fn create_new(&self, name: &str, backend: Backend, branch: &str) -> WorkspaceStatus {
        self.create(name, backend, new_branch(branch, "main"))
            .unwrap()
    }

    fn list(&self) -> Vec<WorkspaceStatus> {
        workspace::list(&self.lab.g, &self.ctx()).unwrap()
    }

    fn status(&self, name: &str) -> WorkspaceStatus {
        self.list()
            .into_iter()
            .find(|s| s.kind != WorkspaceKind::Main && s.name == name)
            .unwrap_or_else(|| panic!("workspace {name} not listed"))
    }

    fn remove(&self, name: &str, confirmed: bool) -> Result<(), SyncError> {
        workspace::remove(&self.lab.g, &self.ctx(), &rec(name), confirmed)
    }

    fn rev(&self, dir: &Path, rev: &str) -> String {
        git(dir, &["rev-parse", rev])
    }

    /// 按统一规则解析分支基准。
    fn base(&self, branch: &str) -> (String, BaseSource) {
        let records = workspace::records(&self.lab.g, self.dev()).unwrap();
        BaseResolver::new(&self.lab.g, &records, "main").resolve(&self.lab.g, self.dev(), branch)
    }

    fn has_branch(&self, branch: &str) -> bool {
        !git(
            self.dev(),
            &["for-each-ref", &format!("refs/heads/{branch}")],
        )
        .is_empty()
    }

    /// 内网主线前进 → 导入 → 同步开发仓库；返回新的主线提交。
    fn advance_mainline(&self, text: &str) -> String {
        let tip = self.lab.bump(text);
        let p = self.lab.export(false);
        self.lab.import(&p.file, None).unwrap();
        self.lab.sync_dev().unwrap();
        tip
    }

    fn our_checkouts(&self) -> Vec<ovnfs::Checkout> {
        let prefix = format!("{}-", self.project);
        self.ovnfs
            .as_ref()
            .map(|o| o.list().unwrap())
            .unwrap_or_default()
            .into_iter()
            .filter(|c| c.name.starts_with(&prefix))
            .collect()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        if let Some(o) = &self.ovnfs {
            for c in self.our_checkouts() {
                if let Err(e) = o.remove(&self.lab.g, &c.name, &c.id, true) {
                    eprintln!("cleanup: ovnfs rm {} failed: {e}", c.name);
                }
            }
        }
    }
}

fn rec(name: &str) -> WorkspaceRef {
    WorkspaceRef::Recorded { name: name.into() }
}

/// 在应用外为开发仓库的 `branch` 创建 ovnfs checkout（相当于其他工具创建的）。
fn external_checkout(env: &Env, suffix: &str, branch: &str) -> (ovnfs::Checkout, PathBuf) {
    git(env.dev(), &["branch", branch, "main"]);
    let c = env
        .ovnfs
        .as_ref()
        .unwrap()
        .new_checkout(
            &env.lab.g,
            env.dev(),
            &format!("{}-{suffix}", env.project),
            branch,
        )
        .unwrap();
    let dir = PathBuf::from(&c.path);
    (c, dir)
}

fn externals(env: &Env) -> Vec<WorkspaceStatus> {
    env.list()
        .into_iter()
        .filter(|s| s.kind == WorkspaceKind::External)
        .collect()
}

fn new_branch(branch: &str, base: &str) -> BranchChoice {
    BranchChoice::New {
        branch: branch.into(),
        base: base.into(),
    }
}

fn existing(branch: &str) -> BranchChoice {
    BranchChoice::Existing {
        branch: branch.into(),
    }
}

fn expect_conflict<T: std::fmt::Debug>(r: Result<T, SyncError>, needle: &str) {
    match r {
        Err(SyncError::Conflict(m)) => {
            assert!(m.contains(needle), "message {m:?} lacks {needle:?}")
        }
        other => panic!("expected Conflict containing {needle:?}, got {other:?}"),
    }
}

fn expect_invalid<T: std::fmt::Debug>(r: Result<T, SyncError>, needle: &str) {
    match r {
        Err(SyncError::Invalid(m)) => assert!(m.contains(needle), "message {m:?} lacks {needle:?}"),
        other => panic!("expected Invalid containing {needle:?}, got {other:?}"),
    }
}

// ---------- worktree 后端 ----------

#[test]
fn invalid_names_and_bases_are_rejected_without_side_effects() {
    let env = Env::new();
    for bad in [
        "",
        "Upper",
        "-x",
        ".x",
        "a b",
        "a/b",
        "中文",
        &"x".repeat(49),
    ] {
        expect_invalid(
            env.create(bad, Backend::Worktree, new_branch("feature/x", "main")),
            "名称",
        );
    }
    expect_invalid(
        env.create("ok", Backend::Worktree, new_branch("bad..name", "main")),
        "分支名",
    );
    expect_invalid(
        env.create("ok", Backend::Worktree, new_branch("feature/x", "nope")),
        "nope",
    );
    expect_invalid(
        env.create("ok", Backend::Worktree, existing("nope")),
        "nope",
    );
    assert!(!env.has_branch("feature/x"));
    assert!(!env.ws_root.exists() || std::fs::read_dir(&env.ws_root).unwrap().next().is_none());
    assert_eq!(env.list().len(), 1);
}

#[test]
fn create_new_branch_from_origin_base_records_base() {
    let env = Env::new();
    // 镜像中另一条基准分支，开发仓库本地没有。
    let release_tip = env.lab.remote.push_commit("release", "r.txt", "release");
    env.advance_mainline("two");
    // 本地 main 落后于 origin/main：新分支必须取 origin/<基准>。
    let origin_main = env.rev(env.dev(), "origin/main");
    assert_ne!(env.rev(env.dev(), "main"), origin_main);

    let ws = env.create_new("login", Backend::Worktree, "feature/login");
    let dir = PathBuf::from(&ws.path);
    assert_eq!(dir, env.ws_root.join(&env.project).join("login"));
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/login"), origin_main);
    assert_eq!(
        git(&dir, &["symbolic-ref", "--short", "HEAD"]),
        "feature/login"
    );
    assert_eq!(
        env.base("feature/login"),
        ("main".into(), BaseSource::Recorded)
    );
    // 不跟踪上游，避免误推。
    assert!(
        support::git_raw(env.dev(), &["config", "branch.feature/login.remote"])
            .stdout
            .is_empty()
    );
    assert_eq!(
        (ws.backend, ws.kind == WorkspaceKind::Main, ws.stale),
        (Backend::Worktree, false, false)
    );
    assert_eq!(
        (ws.branch.as_deref(), ws.base.as_deref()),
        (Some("feature/login"), Some("main"))
    );
    assert_eq!(ws.ahead, Some(0));
    assert_eq!(ws.unharvested, None);

    let ws = env
        .create("rel", Backend::Worktree, new_branch("fix/rel", "release"))
        .unwrap();
    assert_eq!(env.rev(env.dev(), "refs/heads/fix/rel"), release_tip);
    assert_eq!(
        env.base("fix/rel"),
        ("release".into(), BaseSource::Recorded)
    );
    assert_eq!(ws.base.as_deref(), Some("release"));

    // 分支已存在时不能“新建”。
    expect_conflict(
        env.create(
            "again",
            Backend::Worktree,
            new_branch("feature/login", "main"),
        ),
        "已存在",
    );
}

#[test]
fn create_from_existing_branch() {
    let env = Env::new();
    git(env.dev(), &["branch", "--no-track", "topic", "origin/main"]);
    let tip = env.rev(env.dev(), "topic");
    let ws = env
        .create("topic", Backend::Worktree, existing("topic"))
        .unwrap();
    let dir = PathBuf::from(&ws.path);
    assert_eq!(git(&dir, &["symbolic-ref", "--short", "HEAD"]), "topic");
    assert_eq!(env.rev(env.dev(), "topic"), tip);
    assert_eq!(ws.base, None);
    // 没有记录基准时按主线计算。
    assert_eq!(ws.ahead, Some(0));

    // 已有分支保留其记录的基准。
    env.create_new("a", Backend::Worktree, "feature/a");
    env.remove("a", false).unwrap();
    let ws = env
        .create("a2", Backend::Worktree, existing("feature/a"))
        .unwrap();
    assert_eq!(ws.base.as_deref(), Some("main"));
}

#[test]
fn base_prefers_record_then_origin_upstream_then_workspace_then_mainline() {
    let env = Env::new();
    env.lab.remote.push_commit("release", "r.txt", "release");
    env.advance_mainline("two");
    let base = |b: &str| env.base(b);
    let mainline = ("main".to_string(), BaseSource::Mainline);

    // 上游为 origin/<分支>。
    git(env.dev(), &["branch", "--track", "up", "origin/release"]);
    assert_eq!(base("up"), ("release".into(), BaseSource::Upstream));
    // 记录的基准优先于上游。
    git(env.dev(), &["config", "branch.up.offlineSyncBase", "main"]);
    assert_eq!(base("up"), ("main".into(), BaseSource::Recorded));
    // 本地分支作为上游（remote = .）不算。
    git(env.dev(), &["branch", "--track", "local-up", "main"]);
    assert_eq!(base("local-up"), mainline);
    // 其他 remote 的上游不算。
    git(env.dev(), &["branch", "other-up", "main"]);
    git(env.dev(), &["config", "branch.other-up.remote", "upstream"]);
    git(
        env.dev(),
        &["config", "branch.other-up.merge", "refs/heads/release"],
    );
    assert_eq!(base("other-up"), mainline);
    // 没有上游，也不在任何工作区中。
    git(env.dev(), &["branch", "plain", "main"]);
    assert_eq!(base("plain"), mainline);

    // 使用已有分支新建工作区时固定基准，之后改上游不影响。
    git(
        env.dev(),
        &["branch", "--track", "pinned", "origin/release"],
    );
    let ws = env
        .create("pinned", Backend::Worktree, existing("pinned"))
        .unwrap();
    assert_eq!(ws.base.as_deref(), Some("release"));
    git(
        env.dev(),
        &["branch", "--set-upstream-to=origin/main", "pinned"],
    );
    assert_eq!(base("pinned"), ("release".into(), BaseSource::Recorded));
}

#[test]
fn branch_created_inside_workspace_takes_workspace_base() {
    let env = Env::new();
    env.lab.remote.push_commit("release", "r.txt", "release");
    env.advance_mainline("two");
    let ws = env
        .create("rel", Backend::Worktree, new_branch("fix/rel", "release"))
        .unwrap();
    let dir = PathBuf::from(&ws.path);
    git(&dir, &["checkout", "-q", "-b", "feat-x"]);
    commit(&dir, "x.txt", "x");

    assert_eq!(
        base_and_workspace(&env, "feat-x"),
        ("release".into(), BaseSource::Workspace, Some("rel".into()))
    );
    // 离开工作区后没有可推断的来源（列表只读，不固化）。
    git(&dir, &["checkout", "-q", "fix/rel"]);
    assert_eq!(env.base("feat-x"), ("main".into(), BaseSource::Mainline));
    assert!(
        support::git_raw(env.dev(), &["config", "branch.feat-x.offlineSyncBase"])
            .stdout
            .is_empty()
    );
}

fn base_and_workspace(env: &Env, branch: &str) -> (String, BaseSource, Option<String>) {
    let listed = return_export::branches(&env.lab.g, env.dev(), "main", None, false).unwrap();
    let b = listed.into_iter().find(|b| b.branch == branch).unwrap();
    (b.base, b.base_source, b.workspace)
}

fn external_worktree(env: &Env, name: &str, args: &[&str]) -> PathBuf {
    let dir = env.lab.path(name);
    let mut a = vec!["worktree", "add", "-q", dir.to_str().unwrap()];
    a.extend_from_slice(args);
    git(env.dev(), &a);
    dir
}

/// 外部 worktree 按名称排序（`git worktree list` 的顺序不作约定）。
fn external_worktrees(env: &Env) -> Vec<WorkspaceStatus> {
    let mut out: Vec<_> = externals(env)
        .into_iter()
        .filter(|s| s.backend == Backend::Worktree)
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap()
}

#[test]
fn external_worktrees_are_listed_once_with_upstream_base() {
    let env = Env::new();
    env.lab.remote.push_commit("release", "r.txt", "release");
    env.advance_mainline("two");
    let app = env.create_new("app", Backend::Worktree, "feature/app");
    let xxx = external_worktree(
        &env,
        "xxx",
        &["-b", "feature/xxx", "--track", "origin/release"],
    );
    commit(&xxx, "x.txt", "one");
    std::fs::write(xxx.join("dirty.txt"), "dirty").unwrap();
    let plain = external_worktree(&env, "plain", &["-b", "plain", "origin/main"]);
    let detached = external_worktree(&env, "detached", &["--detach", "origin/main"]);

    let list = env.list();
    // 应用创建的 worktree 只显示一次。
    assert_eq!(list.iter().filter(|s| s.path == app.path).count(), 1);
    let ext = external_worktrees(&env);
    assert_eq!(
        ext.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["detached", "plain", "xxx"]
    );
    let x = &ext[2];
    assert_eq!(canonical(Path::new(&x.path)), canonical(&xxx));
    assert_eq!(x.checkout_id, None);
    assert_eq!(
        (x.branch.as_deref(), x.base.as_deref(), x.ahead),
        (Some("feature/xxx"), Some("release"), Some(1))
    );
    assert_eq!(x.change_count, 1);
    assert!(x.head.is_some());
    // 没有上游：基准为主线。
    assert_eq!(ext[1].base.as_deref(), Some("main"));
    assert_eq!(ext[1].ahead, Some(0));
    // 分离 HEAD：仍列出，没有分支、基准与新提交数。
    assert_eq!(
        (
            ext[0].branch.as_deref(),
            ext[0].base.as_deref(),
            ext[0].ahead
        ),
        (None, None, None)
    );
    assert!(ext[0].head.is_some());

    // 打开目录的允许范围包含外部 worktree。
    let roots = workspace::dirs(&env.lab.g, env.dev(), None).unwrap();
    for d in [&xxx, &plain, &detached] {
        paths::check(d, &roots).unwrap();
    }
    let elsewhere = env.lab.path("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    assert!(paths::check(&elsewhere, &roots).is_err());

    // 回传导出显示所属工作区，但没有收回目标。
    let rb = return_export::branches(&env.lab.g, env.dev(), "main", None, false).unwrap();
    let b = rb.iter().find(|b| b.branch == "feature/xxx").unwrap();
    assert_eq!(
        (b.workspace.as_deref(), b.base.as_str(), b.commits),
        (Some("xxx"), "release", 1)
    );
    assert_eq!(b.harvest_target, None);

    // 检出的分支被占用。
    expect_conflict(
        env.create("again", Backend::Worktree, existing("feature/xxx")),
        "xxx",
    );

    // 目录被删除（prunable）后不再显示。
    std::fs::remove_dir_all(&plain).unwrap();
    assert_eq!(
        external_worktrees(&env)
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["detached", "xxx"]
    );
    // 应用外 `git worktree remove` 后消失。
    git(
        env.dev(),
        &["worktree", "remove", "--force", detached.to_str().unwrap()],
    );
    assert_eq!(external_worktrees(&env).len(), 1);
}

#[test]
fn occupied_branches_and_duplicate_names_are_rejected() {
    let env = Env::new();
    // 主工作树检出的 main。
    expect_conflict(env.create("m", Backend::Worktree, existing("main")), "正被");
    let ws = env.create_new("one", Backend::Worktree, "feature/x");
    expect_conflict(
        env.create("two", Backend::Worktree, existing("feature/x")),
        "正被",
    );
    expect_conflict(
        env.create("one", Backend::Worktree, new_branch("feature/y", "main")),
        "已被使用",
    );
    assert!(!env.has_branch("feature/y"));
    let names: Vec<_> = env.list().into_iter().map(|s| s.name).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!env.ws_root.join(&env.project).join("two").exists());
    assert!(!env.ws_root.join(&env.project).join("m").exists());
    assert!(Path::new(&ws.path).is_dir());

    // 目标目录已被占用。
    let blocked = env.ws_root.join(&env.project).join("blocked");
    std::fs::create_dir_all(&blocked).unwrap();
    std::fs::write(blocked.join("keep.txt"), "x").unwrap();
    expect_conflict(
        env.create("blocked", Backend::Worktree, existing("main")),
        "正被",
    );
    let r = env.create(
        "blocked",
        Backend::Worktree,
        new_branch("feature/z", "main"),
    );
    assert!(matches!(r, Err(SyncError::Conflict(_))), "{r:?}");
    assert_eq!(
        std::fs::read_to_string(blocked.join("keep.txt")).unwrap(),
        "x"
    );
}

#[test]
fn list_shows_main_worktree_changes_and_ahead() {
    let env = Env::new();
    let ws = env.create_new("feat", Backend::Worktree, "feature/x");
    let dir = PathBuf::from(&ws.path);
    commit(&dir, "b.txt", "one");
    let head = commit(&dir, "c.txt", "two");
    std::fs::write(dir.join("b.txt"), "edited").unwrap();
    std::fs::write(dir.join("new.txt"), "new").unwrap();
    std::fs::write(env.dev().join("dirty.txt"), "dirty").unwrap();

    let list = env.list();
    assert_eq!(list.len(), 2);
    let main = &list[0];
    assert_eq!(main.kind, WorkspaceKind::Main);
    assert_eq!(main.branch.as_deref(), Some("main"));
    assert!(Path::new(&main.path) == env.dev());
    assert_eq!(main.change_count, 1);
    assert!(main.changes[0].contains("dirty.txt"));
    assert_eq!(main.ahead, Some(0));

    let s = &list[1];
    assert!(s.kind == WorkspaceKind::Recorded && !s.stale);
    assert_eq!(s.current_branch.as_deref(), Some("feature/x"));
    assert_eq!(s.change_count, 2);
    assert!(s.changes.iter().any(|c| c.contains("b.txt")));
    assert!(s.changes.iter().any(|c| c.contains("new.txt")));
    assert_eq!(s.ahead, Some(2));
    assert_eq!(s.head.as_ref().map(|h| h.sha.as_str()), Some(head.as_str()));

    // 主线前进后，相对基准的新提交数不变（基准不会被自动合并）。
    env.advance_mainline("upstream");
    assert_eq!(env.status("feat").ahead, Some(2));

    // 用户在工作区里切换了分支。
    git(&dir, &["stash", "-u", "-q"]);
    git(&dir, &["checkout", "-qb", "other"]);
    let s = env.status("feat");
    assert_eq!(s.branch.as_deref(), Some("feature/x"));
    assert_eq!(s.current_branch.as_deref(), Some("other"));

    // 主工作树不是可删除的工作区。
    let r = env.remove("开发仓库", true);
    assert!(r.is_err());
    assert!(env.dev().join(".git").is_dir());
    assert!(env.dev().join("dirty.txt").exists());
}

#[test]
fn remove_clean_workspace_keeps_branch() {
    let env = Env::new();
    let ws = env.create_new("feat", Backend::Worktree, "feature/x");
    let head = commit(Path::new(&ws.path), "b.txt", "work");
    env.remove("feat", false).unwrap();
    assert!(!Path::new(&ws.path).exists());
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), head);
    assert_eq!(env.list().len(), 1);
    assert!(!git(env.dev(), &["worktree", "list"]).contains(&ws.path));
    expect_invalid(env.remove("feat", true), "feat");
    // 名称可重新使用。
    env.create("feat", Backend::Worktree, existing("feature/x"))
        .unwrap();
}

#[test]
fn remove_dirty_workspace_requires_confirmation() {
    let env = Env::new();
    let ws = env.create_new("feat", Backend::Worktree, "feature/x");
    let dir = PathBuf::from(&ws.path);
    let head = commit(&dir, "b.txt", "work");
    std::fs::write(dir.join("b.txt"), "uncommitted").unwrap();
    std::fs::write(dir.join("u.txt"), "untracked").unwrap();

    expect_conflict(env.remove("feat", false), "2 个未提交的修改");
    assert_eq!(
        std::fs::read_to_string(dir.join("b.txt")).unwrap(),
        "uncommitted"
    );
    assert_eq!(env.status("feat").change_count, 2);

    env.remove("feat", true).unwrap();
    assert!(!dir.exists());
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), head);
    assert_eq!(env.list().len(), 1);
}

#[test]
fn externally_deleted_worktree_is_stale_and_cleanable() {
    let env = Env::new();
    let ws = env.create_new("feat", Backend::Worktree, "feature/x");
    let head = commit(Path::new(&ws.path), "b.txt", "work");
    std::fs::write(Path::new(&ws.path).join("b.txt"), "dirty").unwrap();
    std::fs::remove_dir_all(&ws.path).unwrap();

    let s = env.status("feat");
    assert!(s.stale);
    assert_eq!((s.change_count, s.ahead), (0, None));
    // 失效的工作区无需确认即可清理。
    env.remove("feat", false).unwrap();
    assert_eq!(env.list().len(), 1);
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), head);
    assert!(!git(env.dev(), &["worktree", "list", "--porcelain"]).contains("feat"));
    // 分支不再被占用。
    let ws = env
        .create("again", Backend::Worktree, existing("feature/x"))
        .unwrap();
    assert_eq!(git(Path::new(&ws.path), &["rev-parse", "HEAD"]), head);
}

#[test]
fn harvest_and_ovnfs_without_ovnfs_are_rejected() {
    let env = Env::new();
    env.create_new("feat", Backend::Worktree, "feature/x");
    expect_invalid(
        workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None),
        "无需收回",
    );
    workspace::refresh(&env.lab.g, &env.ctx(), &rec("feat")).unwrap();
    // 未检测到 ovnfs 时不能建 ovnfs 工作区，也不留下分支。
    expect_invalid(
        env.create("o", Backend::Ovnfs, new_branch("feature/o", "main")),
        "ovnfs",
    );
    assert!(!env.has_branch("feature/o"));
}

// ---------- ovnfs 检测 ----------

#[test]
fn ovnfs_detection_reports_problems() {
    let (s, o) = ovnfs::detect(Some("/definitely/missing/ovnfs"));
    assert!(o.is_none() && !s.available);
    assert_eq!(s.problem.as_deref(), Some("未检测到 ovnfs"));

    // 能运行但版本输出不对的程序（Windows 没有 /bin/echo）。
    #[cfg(unix)]
    {
        let (s, o) = ovnfs::detect(Some("/bin/echo"));
        assert!(o.is_none() && !s.available);
        assert!(s.problem.unwrap().contains("版本"));
    }
}

// ---------- ovnfs 后端 ----------

#[test]
fn ovnfs_create_leaves_dev_untouched_and_lists_real_checkout() {
    let Some(env) = Env::with_ovnfs("ovnfs_create") else {
        return;
    };
    std::fs::write(env.dev().join("a.txt"), "dev edit").unwrap();
    let dev_head = env.rev(env.dev(), "HEAD");
    let dev_status = git(env.dev(), &["status", "--porcelain"]);

    let ws = env.create_new("login", Backend::Ovnfs, "feature/login");
    let dir = PathBuf::from(&ws.path);
    assert_eq!(
        (ws.backend, ws.stale, ws.unharvested, ws.diverged),
        (Backend::Ovnfs, false, Some(0), false)
    );
    assert_eq!(ws.base.as_deref(), Some("main"));
    assert_eq!(
        env.rev(env.dev(), "refs/heads/feature/login"),
        env.rev(env.dev(), "origin/main")
    );
    assert_eq!(
        git(&dir, &["symbolic-ref", "--short", "HEAD"]),
        "feature/login"
    );
    assert_eq!(env.rev(&dir, "HEAD"), env.rev(env.dev(), "origin/main"));
    // checkout 从分支开始，不带开发仓库的未提交修改；开发仓库不变。
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "one");
    assert_eq!(ws.change_count, 0);
    assert_eq!(env.rev(env.dev(), "HEAD"), dev_head);
    assert_eq!(git(env.dev(), &["status", "--porcelain"]), dev_status);
    assert_eq!(
        std::fs::read_to_string(env.dev().join("a.txt")).unwrap(),
        "dev edit"
    );

    // 真实 `ovnfs ls --json` 的形状能被解析，并能找到这个 checkout。
    let listed = env.our_checkouts();
    assert_eq!(listed.len(), 1);
    let c = &listed[0];
    assert_eq!(c.name, format!("{}-login", env.project));
    assert!(!c.id.is_empty());
    assert!(Path::new(&c.path) == dir);
    assert!(Path::new(&c.source).canonicalize().unwrap() == env.dev().canonicalize().unwrap());

    // 被 ovnfs 工作区占用的分支不能再被使用；同名也不行。
    expect_conflict(
        env.create("dup", Backend::Worktree, existing("feature/login")),
        "ovnfs 工作区 login",
    );
    expect_conflict(
        env.create("login", Backend::Ovnfs, new_branch("feature/other", "main")),
        "已被使用",
    );
    assert!(!env.has_branch("feature/other"));
}

#[test]
fn ovnfs_create_failure_rolls_back_new_branch() {
    let Some(env) = Env::with_ovnfs("ovnfs_create_failure") else {
        return;
    };
    // 另一个仓库先占用同一个 checkout 名称（ovnfs 名称全局唯一）。
    let squatter = env.lab.path("squatter");
    git(
        env.lab.root.path(),
        &["init", "-q", "-b", "main", squatter.to_str().unwrap()],
    );
    commit(&squatter, "f.txt", "x");
    env.ovnfs
        .as_ref()
        .unwrap()
        .new_checkout(
            &env.lab.g,
            &squatter,
            &format!("{}-taken", env.project),
            "main",
        )
        .unwrap();

    let r = env.create("taken", Backend::Ovnfs, new_branch("feature/taken", "main"));
    assert!(r.is_err(), "{r:?}");
    assert!(
        !env.has_branch("feature/taken"),
        "branch created for a failed checkout must be removed"
    );
    assert_eq!(env.list().len(), 1);
}

#[test]
fn ovnfs_commits_are_counted_and_harvested() {
    let Some(env) = Env::with_ovnfs("ovnfs_harvest") else {
        return;
    };
    let ws = env.create_new("feat", Backend::Ovnfs, "feature/x");
    let dir = PathBuf::from(&ws.path);
    let start = env.rev(env.dev(), "refs/heads/feature/x");
    commit(&dir, "b.txt", "one");
    let head = commit(&dir, "c.txt", "two");
    std::fs::write(dir.join("b.txt"), "not committed").unwrap();

    let s = env.status("feat");
    assert_eq!(
        (s.unharvested, s.diverged, s.ahead),
        (Some(2), false, Some(2))
    );
    assert_eq!(s.change_count, 1);
    // 开发仓库的分支尚未变化。
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), start);

    // 未收回的提交在删除前需要确认。
    expect_conflict(env.remove("feat", false), "2 个未收回的提交");
    assert!(dir.is_dir());

    let dev_status = git(env.dev(), &["status", "--porcelain"]);
    let out = workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None).unwrap();
    assert_eq!(out.branch, "feature/x");
    assert_eq!(out.old.as_deref(), Some(start.as_str()));
    assert_eq!(out.new, head);
    assert_eq!((out.commits, out.uncommitted), (2, 1));
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), head);
    assert_eq!(git(env.dev(), &["status", "--porcelain"]), dev_status);
    assert_eq!(git(env.dev(), &["symbolic-ref", "--short", "HEAD"]), "main");
    assert!(git(env.dev(), &["for-each-ref", "refs/offline-sync"]).is_empty());
    let s = env.status("feat");
    assert_eq!((s.unharvested, s.diverged), (Some(0), false));

    // 再次收回是空操作。
    let again = workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None).unwrap();
    assert_eq!(again.commits, 0);

    // 收回后只剩未提交修改，仍需确认；确认后 checkout 消失、分支保留。
    expect_conflict(env.remove("feat", false), "1 个未提交的修改");
    env.remove("feat", true).unwrap();
    assert!(env.our_checkouts().is_empty());
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), head);
    assert_eq!(env.list().len(), 1);
}

#[test]
fn ovnfs_harvest_rejected_when_dev_branch_diverged() {
    let Some(env) = Env::with_ovnfs("ovnfs_diverged") else {
        return;
    };
    let ws = env.create_new("feat", Backend::Ovnfs, "feature/x");
    let dir = PathBuf::from(&ws.path);
    commit(&dir, "b.txt", "in checkout");

    // 开发仓库中同名分支另有提交（借一个临时 worktree 提交）。
    let side = env.lab.path("side");
    git(
        env.dev(),
        &["worktree", "add", "-q", side.to_str().unwrap(), "feature/x"],
    );
    let dev_tip = commit(&side, "d.txt", "in dev");
    git(env.dev(), &["worktree", "remove", side.to_str().unwrap()]);

    let s = env.status("feat");
    assert!(s.diverged);
    assert_eq!(s.unharvested, Some(1));
    let r = workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None);
    expect_conflict(r, "工作区中整合");
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/x"), dev_tip);
    assert!(git(env.dev(), &["for-each-ref", "refs/offline-sync"]).is_empty());

    // 在工作区中整合开发仓库的提交后可以收回。
    git(
        &dir,
        &["fetch", "-q", env.dev().to_str().unwrap(), "feature/x"],
    );
    git(&dir, &["merge", "-q", "--no-edit", "FETCH_HEAD"]);
    let s = env.status("feat");
    assert!(!s.diverged);
    let out = workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None).unwrap();
    assert_eq!(out.old.as_deref(), Some(dev_tip.as_str()));
    assert_eq!(
        env.rev(env.dev(), "refs/heads/feature/x"),
        env.rev(&dir, "HEAD")
    );
}

#[test]
fn ovnfs_refresh_updates_origin_refs_only() {
    let Some(env) = Env::with_ovnfs("ovnfs_refresh") else {
        return;
    };
    let ws = env.create_new("feat", Backend::Ovnfs, "feature/x");
    let dir = PathBuf::from(&ws.path);
    let head = commit(&dir, "b.txt", "work");
    std::fs::write(dir.join("b.txt"), "dirty").unwrap();
    let old_origin = env.rev(&dir, "refs/remotes/origin/main");

    let tip = env.advance_mainline("upstream");
    env.lab.remote.push_commit("release", "r.txt", "release");
    git(&env.lab.remote.seed, &["tag", "v9"]);
    git(&env.lab.remote.seed, &["push", "-q", "origin", "v9"]);
    let p = env.lab.export(false);
    env.lab.import(&p.file, None).unwrap();
    env.lab.sync_dev().unwrap();
    // 刷新前 checkout 里的基线还是旧的。
    assert_eq!(env.rev(&dir, "refs/remotes/origin/main"), old_origin);

    let status = git(&dir, &["status", "--porcelain"]);
    workspace::refresh(&env.lab.g, &env.ctx(), &rec("feat")).unwrap();
    assert_eq!(env.rev(&dir, "refs/remotes/origin/main"), tip);
    assert_eq!(
        env.rev(&dir, "refs/remotes/origin/release"),
        env.rev(env.dev(), "origin/release")
    );
    assert_eq!(
        env.rev(&dir, "refs/tags/v9"),
        env.rev(env.dev(), "refs/tags/v9")
    );
    assert_eq!(env.rev(&dir, "HEAD"), head);
    assert_eq!(git(&dir, &["symbolic-ref", "--short", "HEAD"]), "feature/x");
    assert_eq!(git(&dir, &["status", "--porcelain"]), status);
    assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "dirty");
    // 新的 origin/main 不在工作区分支里：相对基准仍是 1 个新提交，未收回仍是 1。
    let s = env.status("feat");
    assert_eq!((s.ahead, s.unharvested), (Some(1), Some(1)));
}

#[test]
fn ovnfs_checkout_removed_externally_is_stale() {
    let Some(env) = Env::with_ovnfs("ovnfs_stale") else {
        return;
    };
    let ws = env.create_new("feat", Backend::Ovnfs, "feature/x");
    let head = commit(Path::new(&ws.path), "b.txt", "lost");
    let c = env.our_checkouts().pop().unwrap();
    env.ovnfs
        .as_ref()
        .unwrap()
        .remove(&env.lab.g, &c.name, &c.id, true)
        .unwrap();

    let s = env.status("feat");
    assert!(s.stale);
    assert_eq!(s.unharvested, None);
    env.remove("feat", false).unwrap();
    assert_eq!(env.list().len(), 1);
    assert_ne!(env.rev(env.dev(), "refs/heads/feature/x"), head);
    assert!(env.has_branch("feature/x"));
}

// ---------- 外部 ovnfs checkout ----------

#[test]
fn external_checkouts_listed_once_and_scoped_to_dev_repo() {
    let Some(env) = Env::with_ovnfs("external_list") else {
        return;
    };
    let (c, dir) = external_checkout(&env, "outside", "feature/ext");
    // 应用创建的 ovnfs 工作区不重复出现为外部 checkout。
    env.create_new("mine", Backend::Ovnfs, "feature/mine");
    // 其他仓库的 checkout 不出现。
    let other = env.lab.path("other");
    git(
        env.lab.root.path(),
        &["init", "-q", "-b", "main", other.to_str().unwrap()],
    );
    commit(&other, "f.txt", "x");
    env.ovnfs
        .as_ref()
        .unwrap()
        .new_checkout(
            &env.lab.g,
            &other,
            &format!("{}-other", env.project),
            "main",
        )
        .unwrap();

    let ext = externals(&env);
    assert_eq!(ext.len(), 1, "{ext:?}");
    let s = &ext[0];
    assert_eq!(s.name, c.name);
    assert_eq!(s.checkout_id.as_deref(), Some(c.id.as_str()));
    assert_eq!(Path::new(&s.path), dir);
    assert_eq!(s.branch.as_deref(), Some("feature/ext"));
    assert_eq!((s.unharvested, s.diverged), (Some(0), false));
    let all = env.list();
    assert_eq!(
        all.iter()
            .filter(|s| s.kind == WorkspaceKind::Recorded)
            .count(),
        1
    );
    assert_eq!(all.len(), 3);
    // 工作区目录（打开目录的允许范围）包含外部 checkout。
    let dirs = workspace::dirs(&env.lab.g, env.dev(), env.ovnfs.as_ref()).unwrap();
    assert!(dirs.contains(&dir), "{dirs:?}");
    assert!(!dirs
        .iter()
        .any(|d| d.ends_with(format!("{}-other", env.project))));
}

#[test]
fn external_checkout_harvest_refresh_and_no_delete() {
    let Some(env) = Env::with_ovnfs("external_harvest") else {
        return;
    };
    let (c, dir) = external_checkout(&env, "ext", "feature/ext");
    let start = env.rev(env.dev(), "refs/heads/feature/ext");
    commit(&dir, "b.txt", "one");
    let head = commit(&dir, "c.txt", "two");
    std::fs::write(dir.join("b.txt"), "dirty").unwrap();
    let target = WorkspaceRef::External {
        checkout_id: c.id.clone(),
    };

    // 回传导出标记外部 checkout 的未收回提交。
    let rb =
        return_export::branches(&env.lab.g, env.dev(), "main", env.ovnfs.as_ref(), false).unwrap();
    let b = rb.iter().find(|b| b.branch == "feature/ext").unwrap();
    assert_eq!((b.unharvested, b.commits), (2, 0));
    assert_eq!(b.workspace.as_deref(), Some(c.name.as_str()));
    assert_eq!(b.harvest_target.as_ref(), Some(&target));

    // 外部 checkout 检出的分支不能再新建工作区。
    expect_conflict(
        env.create("dup", Backend::Worktree, existing("feature/ext")),
        "外部 ovnfs checkout",
    );

    let dev_status = git(env.dev(), &["status", "--porcelain"]);
    assert!(matches!(
        workspace::harvest(&env.lab.g, &env.ctx(), &target, Some("feature/old")),
        Err(SyncError::Stale(_))
    ));
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/ext"), start);
    let out = workspace::harvest(&env.lab.g, &env.ctx(), &target, Some(&b.branch)).unwrap();
    assert_eq!(out.branch, "feature/ext");
    assert_eq!(out.old.as_deref(), Some(start.as_str()));
    assert_eq!(
        (out.new.as_str(), out.commits, out.uncommitted),
        (head.as_str(), 2, 1)
    );
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/ext"), head);
    assert_eq!(git(env.dev(), &["status", "--porcelain"]), dev_status);
    assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "dirty");
    assert!(git(env.dev(), &["for-each-ref", "refs/offline-sync"]).is_empty());
    assert_eq!(externals(&env)[0].unharvested, Some(0));

    // 刷新只更新 origin/*。
    let tip = env.advance_mainline("upstream");
    workspace::refresh(&env.lab.g, &env.ctx(), &target).unwrap();
    assert_eq!(env.rev(&dir, "refs/remotes/origin/main"), tip);
    assert_eq!(env.rev(&dir, "HEAD"), head);

    // 删除被拒绝，checkout 保留。
    expect_invalid(
        workspace::remove(&env.lab.g, &env.ctx(), &target, true),
        "不能在这里删除",
    );
    assert!(dir.is_dir());
    assert_eq!(env.our_checkouts().len(), 1);

    // 分离 HEAD 时收回报错，开发仓库分支不变。
    git(&dir, &["checkout", "-q", "--detach"]);
    commit(&dir, "d.txt", "detached");
    expect_conflict(
        workspace::harvest(&env.lab.g, &env.ctx(), &target, None),
        "未检出分支",
    );
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/ext"), head);

    // 未知 checkout ID 被拒绝。
    let unknown = WorkspaceRef::External {
        checkout_id: "no-such-id".into(),
    };
    assert!(workspace::harvest(&env.lab.g, &env.ctx(), &unknown, None).is_err());
}

#[test]
fn ovnfs_renamed_branch_is_harvested_and_old_branch_retired() {
    let Some(env) = Env::with_ovnfs("ovnfs_rename") else {
        return;
    };
    let ws = env.create_new("feat", Backend::Ovnfs, "feature/x");
    let dir = PathBuf::from(&ws.path);
    git(&dir, &["branch", "-m", "feature/x", "feature/y"]);
    let head = commit(&dir, "b.txt", "one");

    let s = env.status("feat");
    assert_eq!(s.unharvested, Some(1));
    assert_eq!(s.current_branch.as_deref(), Some("feature/y"));
    // 改名后的分支被占用，不能再用它新建工作区。
    git(env.dev(), &["branch", "feature/y", "main"]);
    expect_conflict(
        env.create("other", Backend::Ovnfs, existing("feature/y")),
        "feat",
    );
    git(env.dev(), &["branch", "-D", "feature/y"]);

    let out = workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), Some("feature/y")).unwrap();
    assert_eq!((out.branch.as_str(), out.commits), ("feature/y", 1));
    assert_eq!(out.retired.as_deref(), Some("feature/x"));
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/y"), head);
    assert!(!env.has_branch("feature/x"));
    assert!(git(env.dev(), &["for-each-ref", "refs/offline-sync"]).is_empty());
    let s = env.status("feat");
    assert_eq!(
        (s.branch.as_deref(), s.unharvested),
        (Some("feature/y"), Some(0))
    );
    assert_eq!(env.base("feature/y"), ("main".into(), BaseSource::Recorded));
}

#[test]
fn ovnfs_renamed_branch_keeps_old_branch_when_not_safe_to_delete() {
    let Some(env) = Env::with_ovnfs("ovnfs_rename_keep") else {
        return;
    };
    // 旧分支被开发仓库主工作树检出：保留。
    let ws = env.create_new("feat", Backend::Ovnfs, "feature/x");
    let dir = PathBuf::from(&ws.path);
    git(&dir, &["branch", "-m", "feature/x", "feature/y"]);
    let head = commit(&dir, "b.txt", "one");
    git(env.dev(), &["checkout", "-q", "feature/x"]);
    let out = workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None).unwrap();
    assert!(out.retired.is_none() && out.kept_reason.is_some());
    assert_eq!(env.rev(env.dev(), "refs/heads/feature/y"), head);
    assert!(env.has_branch("feature/x"));
    assert_eq!(env.status("feat").branch.as_deref(), Some("feature/y"));

    // 分离 HEAD 时拒绝收回。
    git(&dir, &["checkout", "-q", "--detach"]);
    expect_conflict(
        workspace::harvest(&env.lab.g, &env.ctx(), &rec("feat"), None),
        "未检出分支",
    );
}
