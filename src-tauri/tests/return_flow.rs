//! 回传导出、内网接收、快进和清理，使用真实的 Bundle 与工作树。

#[path = "support/lab.rs"]
mod lab;
mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use git_offline_sync_lib::core::error::{Result, SyncError};
use git_offline_sync_lib::core::extranet::return_export::{self, ReturnExport, ReturnSpec};
use git_offline_sync_lib::core::extranet::workspace::{
    self, Backend, BaseSource, BranchChoice, CreateWorkspace, Ctx,
};
use git_offline_sync_lib::core::git::{Git, LogEvent, LogKind};
use git_offline_sync_lib::core::intranet::intake::{self, IntakeOutcome, IntakeSpec, ItemState};
use git_offline_sync_lib::core::intranet::push;
use git_offline_sync_lib::core::package::{self, Kind, Manifest};

use lab::{Lab, PROJECT};
use support::{carry, commit, git, git_raw};

const A: &str = "feature/a";
const B: &str = "feature/b";

fn workspace(lab: &Lab, name: &str, branch: &str, base: &str) -> PathBuf {
    let ctx = Ctx {
        dev: &lab.dev,
        root: &lab.path("workspaces"),
        project: PROJECT,
        mainline: &lab.mainline,
        ovnfs: None,
    };
    let status = workspace::create(
        &lab.g,
        &ctx,
        &CreateWorkspace {
            name: name.into(),
            backend: Backend::Worktree,
            branch: BranchChoice::New {
                branch: branch.into(),
                base: base.into(),
            },
        },
    )
    .unwrap();
    PathBuf::from(status.path)
}

fn export(lab: &Lab, branches: &[&str]) -> Result<ReturnExport> {
    return_export::export(
        &lab.g,
        &ReturnSpec {
            project: PROJECT,
            mirror: &lab.ex_mirror,
            dev: &lab.dev,
            transfer: &lab.ex_transfer,
            branches: &branches.iter().map(|&b| b.to_string()).collect::<Vec<_>>(),
        },
    )
}

fn back(lab: &Lab, branches: &[&str]) -> ReturnExport {
    let exported = export(lab, branches).unwrap();
    carry(&exported.file, &lab.ex_transfer, &lab.in_transfer);
    exported
}

fn manifest(lab: &Lab, file: &str) -> Manifest {
    Manifest::read(&lab.ex_transfer.join(package::manifest_name(file))).unwrap()
}

fn intake_spec<'a>(lab: &'a Lab, work: &'a Path, url: &'a str) -> IntakeSpec<'a> {
    IntakeSpec {
        project: PROJECT,
        mainline: &lab.mainline,
        gitlab_url: url,
        work,
        mirror: &lab.in_mirror,
    }
}

fn receive(lab: &Lab, work: &Path, file: &str) -> Result<IntakeOutcome> {
    intake::import(
        &lab.g,
        &intake_spec(lab, work, &lab.remote.url()),
        &lab.in_transfer.join(file),
    )
}

fn clone_work(lab: &Lab) -> PathBuf {
    let work = lab.path("work");
    intake::ensure_work_repo(&lab.g, &lab.remote.url(), &work, &lab.in_mirror).unwrap();
    work
}

fn refs(dir: &Path) -> String {
    git(dir, &["for-each-ref", "--format=%(refname) %(objectname)"])
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

fn oid(dir: &Path, branch: &str) -> String {
    git(dir, &["rev-parse", &format!("refs/heads/{branch}")])
}

fn change(lab: &Lab) -> (PathBuf, String) {
    let ws = workspace(lab, "first", A, "main");
    let oid = commit(&ws, "a.txt", "feature version");
    (ws, oid)
}

#[test]
fn lists_only_new_local_commits_and_allocates_sequences_across_worktrees() {
    let lab = Lab::new();
    let release = lab
        .remote
        .push_commit("release/1.2", "release.txt", "release");
    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    lab.sync_dev().unwrap();
    let first = workspace(&lab, "first", "hotfix/x", "release/1.2");
    let second = workspace(&lab, "second", B, "main");
    let initial_seq = lab.state().unwrap().back_seq;
    let files = std::fs::read_dir(&lab.ex_transfer).unwrap().count();
    assert!(
        return_export::branches(&lab.g, &lab.dev, "main", None, false)
            .unwrap()
            .is_empty()
    );
    let all = return_export::branches(&lab.g, &lab.dev, "main", None, true).unwrap();
    assert_eq!(
        all.iter().map(|b| b.branch.as_str()).collect::<Vec<_>>(),
        [B, "hotfix/x", "main"]
    );
    assert!(all.iter().all(|b| b.commits == 0 && b.head.is_some()));
    for branches in [&[][..], &["hotfix/x", B][..]] {
        let err = export(&lab, branches).unwrap_err();
        assert!(
            matches!(&err, SyncError::Invalid(m) if m.contains("至少选择一个分支") || m.contains("没有需要回传的新提交")),
            "{err:?}"
        );
    }
    assert_eq!(std::fs::read_dir(&lab.ex_transfer).unwrap().count(), files);
    assert_eq!(lab.state().unwrap().back_seq, initial_seq);

    commit(&first, "fix.txt", "first fix");
    let hotfix = commit(&first, "fix.txt", "second fix");
    std::fs::write(first.join("fix.txt"), "not committed").unwrap();
    let listed = return_export::branches(&lab.g, &lab.dev, "main", None, false).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].branch, "hotfix/x");
    assert_eq!(
        listed[0].commits, 2,
        "release commit is already in origin/*, though not in origin/main"
    );
    assert_eq!(listed[0].base, "release/1.2");
    assert_eq!(listed[0].workspace.as_deref(), Some("first"));

    let one = back(&lab, &["hotfix/x"]);
    assert_eq!(one.seq, initial_seq + 1);
    assert_eq!(lab.state().unwrap().back_seq, one.seq);
    assert!(
        one.warnings.iter().any(|w| w.contains("first")
            && w.contains("有未提交的修改")
            && w.contains("不会被导出")),
        "{:?}",
        one.warnings
    );
    let m = manifest(&lab, &one.file);
    assert_eq!(m.kind, Kind::Back);
    assert_eq!(m.repo_id, lab.state().unwrap().repo_id);
    assert_eq!(m.refs.len(), 1);
    assert_eq!(m.refs[0].name, "refs/heads/hotfix/x");
    assert_eq!(m.refs[0].base.as_deref(), Some("release/1.2"));
    assert_eq!(m.refs[0].oid, hotfix);
    let out = git(
        &lab.dev,
        &["bundle", "verify", lab.payload(&one.file).to_str().unwrap()],
    );
    assert!(
        out.contains(&release),
        "release commit must be a prerequisite: {out}"
    );
    assert_eq!(
        std::fs::read_to_string(first.join("fix.txt")).unwrap(),
        "not committed"
    );

    let feature_b = commit(&second, "b.txt", "second workspace");
    let two = back(&lab, &[B]);
    assert_eq!(two.seq, one.seq + 1);
    assert_eq!(lab.state().unwrap().back_seq, two.seq);
    assert_ne!(one.file, two.file);
    assert_eq!(manifest(&lab, &two.file).refs[0].oid, feature_b);
    assert!(lab.payload(&one.file).is_file());
}

#[test]
fn intake_clones_empty_work_directory_and_saves_receipt() {
    let lab = Lab::ready();
    let (_, feature) = change(&lab);
    let p = back(&lab, &[A]);
    let work = lab.path("work");
    std::fs::create_dir(&work).unwrap();
    let received = receive(&lab, &work, &p.file).unwrap();
    let r = received.receipt;
    assert!(!received.already);
    assert_eq!(
        git(&work, &["config", "remote.origin.url"]),
        lab.remote.url()
    );
    assert_eq!(git(&work, &["rev-parse", "--is-bare-repository"]), "false");
    assert_eq!(git(&work, &["branch", "--show-current"]), "main");
    assert_eq!(head(&work), oid(&lab.remote.bare, "main"));
    assert_eq!((r.seq, &r.file), (p.seq, &p.file));
    assert_eq!(r.key, manifest(&lab, &p.file).identity());
    let local = format!("review/{}/{A}", p.seq);
    assert_eq!(oid(&work, &local), feature);
    let listed = intake::list(&lab.g, &work).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].key, r.key);
    assert_eq!(listed[0].received_at, r.received_at);
    let item = &listed[0].items[0];
    assert_eq!(
        (
            &*item.local,
            &*item.source,
            &*item.base,
            &item.oid,
            item.state
        ),
        (&*local, A, "main", &feature, ItemState::Pending)
    );
    assert!(refs(&work).contains(&format!("refs/offline-sync/receipts/{} ", r.key)));
}

#[test]
fn upstream_base_of_external_worktree_is_carried_and_received() {
    let lab = Lab::new();
    lab.remote
        .push_commit("release/1.2", "release.txt", "release");
    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    lab.sync_dev().unwrap();
    // 应用外创建、跟踪 origin/release/1.2 的 worktree。
    let side = lab.path("side");
    git(
        &lab.dev,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "hotfix/y",
            "--track",
            side.to_str().unwrap(),
            "origin/release/1.2",
        ],
    );
    let fix = commit(&side, "fix.txt", "fix");
    let listed = return_export::branches(&lab.g, &lab.dev, "main", None, false).unwrap();
    assert_eq!(
        (
            listed[0].branch.as_str(),
            listed[0].base.as_str(),
            listed[0].commits,
            listed[0].workspace.as_deref()
        ),
        ("hotfix/y", "release/1.2", 1, Some("side"))
    );
    let p = back(&lab, &["hotfix/y"]);
    assert_eq!(
        manifest(&lab, &p.file).refs[0].base.as_deref(),
        Some("release/1.2")
    );
    let work = clone_work(&lab);
    let r = receive(&lab, &work, &p.file).unwrap().receipt;
    let item = &intake::list(&lab.g, &work).unwrap()[0].items[0];
    assert_eq!(r.items.len(), 1);
    assert_eq!(
        (&*item.base, &item.oid, item.commits.len()),
        ("release/1.2", &fix, 1)
    );
}

#[test]
fn branch_created_inside_workspace_exports_workspace_base_and_pins_it() {
    let lab = Lab::new();
    lab.remote
        .push_commit("release/1.2", "release.txt", "release");
    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    lab.sync_dev().unwrap();
    let ws = workspace(&lab, "yong-hu-guan-li", "feature/rel", "release/1.2");
    git(&ws, &["checkout", "-q", "-b", "hotfix/x"]);
    commit(&ws, "fix.txt", "fix");
    // 不在任何工作区、也没有上游的分支：按主线并提醒。
    git(&lab.dev, &["branch", "--no-track", "orphan", "origin/main"]);
    commit_on(&lab, "orphan");

    let listed = return_export::branches(&lab.g, &lab.dev, "main", None, false).unwrap();
    let hotfix = listed.iter().find(|b| b.branch == "hotfix/x").unwrap();
    assert_eq!(
        (
            hotfix.base.as_str(),
            hotfix.base_source,
            hotfix.workspace.as_deref()
        ),
        (
            "release/1.2",
            BaseSource::Workspace,
            Some("yong-hu-guan-li")
        )
    );

    let p = back(&lab, &["hotfix/x", "orphan"]);
    let m = manifest(&lab, &p.file);
    let base = |name: &str| {
        m.refs
            .iter()
            .find(|r| r.name == format!("refs/heads/{name}"))
            .and_then(|r| r.base.clone())
    };
    assert_eq!(base("hotfix/x").as_deref(), Some("release/1.2"));
    assert_eq!(base("orphan").as_deref(), Some("main"));
    assert!(
        p.warnings
            .iter()
            .any(|w| w == "orphan 未找到基准，已按主线 main 记录"),
        "{:?}",
        p.warnings
    );
    assert!(!p.warnings.iter().any(|w| w.starts_with("hotfix/x")));

    // 导出后基准已固化：切回原分支也不变。
    git(&ws, &["checkout", "-q", "feature/rel"]);
    let listed = return_export::branches(&lab.g, &lab.dev, "main", None, true).unwrap();
    let hotfix = listed.iter().find(|b| b.branch == "hotfix/x").unwrap();
    assert_eq!(
        (hotfix.base.as_str(), hotfix.base_source),
        ("release/1.2", BaseSource::Recorded)
    );
}

/// 在开发仓库的临时 worktree 中给分支加一个提交。
fn commit_on(lab: &Lab, branch: &str) {
    let dir = lab.path(&format!("tmp-{branch}"));
    git(
        &lab.dev,
        &["worktree", "add", "-q", dir.to_str().unwrap(), branch],
    );
    commit(&dir, "orphan.txt", "orphan");
    git(
        &lab.dev,
        &["worktree", "remove", "--force", dir.to_str().unwrap()],
    );
}

#[test]
fn intake_does_not_touch_index_or_worktree_and_replay_preserves_moved_review() {
    let lab = Lab::ready();
    let (_, first) = change(&lab);
    let b = workspace(&lab, "second", B, "main");
    let second = commit(&b, "b.txt", "second feature");
    let p = back(&lab, &[A, B]);
    let work = clone_work(&lab);
    std::fs::write(work.join("a.txt"), "staged").unwrap();
    git(&work, &["add", "a.txt"]);
    std::fs::write(work.join("a.txt"), "unstaged").unwrap();
    let current = head(&work);
    let received = receive(&lab, &work, &p.file).unwrap();
    assert_eq!(head(&work), current);
    assert_eq!(git(&work, &["branch", "--show-current"]), "main");
    assert_eq!(git(&work, &["show", ":a.txt"]), "staged");
    assert_eq!(
        std::fs::read_to_string(work.join("a.txt")).unwrap(),
        "unstaged"
    );
    assert_eq!(received.receipt.items.len(), 2);
    let a = format!("review/{}/{A}", p.seq);
    let b = format!("review/{}/{B}", p.seq);
    assert_eq!(oid(&work, &a), first);
    assert_eq!(oid(&work, &b), second);
    git(
        &work,
        &["update-ref", &format!("refs/heads/{a}"), &current, &first],
    );
    let before = refs(&work);
    let again = receive(&lab, &work, &p.file).unwrap();
    assert!(again.already);
    assert_eq!(again.receipt.key, received.receipt.key);
    assert_eq!(again.receipt.items[0].local, a);
    assert!(again.warnings.iter().any(|s| s.contains("已接收")));
    assert_eq!(refs(&work), before);
}

#[test]
fn wrong_kind_is_rejected_before_cloning() {
    let lab = Lab::new();
    let full = lab.export_only(false);
    let work = lab.path("work");
    let err = receive(&lab, &work, &full.file).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("更新包，应在外网导入")),
        "{err:?}"
    );
    assert!(!work.exists());
}

#[test]
fn wrong_repo_identity_is_rejected_without_receiving() {
    let lab = Lab::ready();
    change(&lab);
    let p = back(&lab, &[A]);
    let work = clone_work(&lab);
    // 工作仓库仍是正常克隆，但主线跟踪引用来自另一段历史。
    git(&work, &["checkout", "-q", "--orphan", "unrelated"]);
    let orphan = commit(&work, "other.txt", "other root");
    git(&work, &["update-ref", "refs/remotes/origin/main", &orphan]);
    let before = refs(&work);
    let err = receive(&lab, &work, &p.file).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("根提交不同")),
        "{err:?}"
    );
    assert_eq!(refs(&work), before);
    assert!(intake::list(&lab.g, &work).unwrap().is_empty());
}

#[test]
fn missing_manifest_and_damaged_payload_do_not_change_refs() {
    let lab = Lab::ready();
    change(&lab);
    let p = back(&lab, &[A]);
    let work = clone_work(&lab);
    let payload = lab.in_transfer.join(&p.file);
    let path = lab.in_transfer.join(package::manifest_name(&p.file));
    let original_manifest = std::fs::read(&path).unwrap();
    let before = refs(&work);
    std::fs::remove_file(&path).unwrap();
    let err = receive(&lab, &work, &p.file).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("缺少清单")),
        "{err:?}"
    );
    assert_eq!(refs(&work), before);
    std::fs::write(path, original_manifest).unwrap();
    let mut bytes = std::fs::read(&payload).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(payload, bytes).unwrap();
    let err = receive(&lab, &work, &p.file).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("不完整或已损坏")),
        "{err:?}"
    );
    assert_eq!(refs(&work), before);
}

fn receive_counting_fetches(lab: &Lab, work: &Path, file: &str) -> (Result<IntakeOutcome>, usize) {
    let fetches = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&fetches);
    let log = move |e: LogEvent| {
        if e.kind == LogKind::Cmd && e.text.contains("fetch --prune origin") {
            count.fetch_add(1, Ordering::Relaxed);
        }
    };
    let result = intake::import(
        &Git::new(None, &log),
        &intake_spec(lab, work, &lab.remote.url()),
        &lab.in_transfer.join(file),
    );
    (result, fetches.load(Ordering::Relaxed))
}

#[test]
fn missing_prerequisite_is_fetched_once_from_gitlab() {
    let lab = Lab::ready();
    let work = clone_work(&lab);
    let original = head(&work);
    let base = lab.bump("base published after work clone");
    let incr = lab.export(false);
    lab.import(&incr.file, None).unwrap();
    lab.sync_dev().unwrap();
    let (_, feature) = change(&lab);
    let p = back(&lab, &[A]);
    assert!(!git_raw(&work, &["cat-file", "-e", &base]).status.success());
    let (result, fetches) = receive_counting_fetches(&lab, &work, &p.file);
    let received = result.unwrap();
    assert_eq!(fetches, 1);
    assert_eq!(git(&work, &["rev-parse", "origin/main"]), base);
    assert_eq!(oid(&work, &received.receipt.items[0].local), feature);
    assert_eq!(head(&work), original);
}

#[test]
fn missing_prerequisite_not_on_gitlab_is_rejected_after_one_fetch() {
    let lab = Lab::ready();
    let work = clone_work(&lab);
    let parent = head(&work);
    let missing = lab.bump("base removed from GitLab");
    let incr = lab.export(false);
    lab.import(&incr.file, None).unwrap();
    lab.sync_dev().unwrap();
    change(&lab);
    let p = back(&lab, &[A]);
    // Keep the newer object inaccessible through the advertised GitLab refs.
    git(
        &lab.remote.bare,
        &["update-ref", "refs/heads/main", &parent, &missing],
    );
    let before = refs(&work);
    let (result, fetches) = receive_counting_fetches(&lab, &work, &p.file);
    let err = result.unwrap_err();
    assert_eq!(fetches, 1);
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("仍缺少回传包依赖的提交") && m.contains(&missing)),
        "{err:?}"
    );
    assert_eq!(refs(&work), before);
}

#[test]
fn back_seq_gap_warns_but_does_not_block_receiving() {
    let lab = Lab::ready();
    let (ws, _) = change(&lab);
    let first = back(&lab, &[A]);
    let work = lab.path("work");
    receive(&lab, &work, &first.file).unwrap();
    commit(&ws, "a.txt", "omitted");
    let gap = export(&lab, &[A]).unwrap();
    let latest = commit(&ws, "a.txt", "latest");
    let third = back(&lab, &[A]);
    let received = receive(&lab, &work, &third.file).unwrap();
    assert!(received
        .warnings
        .iter()
        .any(|w| w.contains(&format!("#{} 尚未接收", gap.seq))));
    assert_eq!(oid(&work, &received.receipt.items[0].local), latest);
    let listed = intake::list(&lab.g, &work).unwrap();
    assert_eq!(
        listed.iter().map(|r| r.seq).collect::<Vec<_>>(),
        [third.seq, first.seq]
    );
}

#[test]
fn fast_forward_creates_absent_branch_or_updates_an_unchecked_branch() {
    for existing in [false, true] {
        let lab = Lab::ready();
        let (_, feature) = change(&lab);
        let p = back(&lab, &[A]);
        let work = clone_work(&lab);
        if existing {
            git(&work, &["branch", A]);
        }
        std::fs::write(work.join("a.txt"), "local modification").unwrap();
        let original = head(&work);
        let r = receive(&lab, &work, &p.file).unwrap().receipt;
        intake::fast_forward(&lab.g, &work, &r.key, A).unwrap();
        assert_eq!(oid(&work, A), feature);
        assert_eq!(head(&work), original);
        assert_eq!(
            std::fs::read_to_string(work.join("a.txt")).unwrap(),
            "local modification"
        );
        assert_eq!(
            intake::list(&lab.g, &work).unwrap()[0].items[0].state,
            ItemState::FastForwarded
        );
    }
}

#[test]
fn clean_linked_worktree_is_fast_forwarded_in_place() {
    let lab = Lab::ready();
    let (_, feature) = change(&lab);
    let p = back(&lab, &[A]);
    let work = clone_work(&lab);
    let linked = lab.path("linked 空格");
    git(
        &work,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            A,
            linked.to_str().unwrap(),
            "main",
        ],
    );
    let original = head(&work);
    let r = receive(&lab, &work, &p.file).unwrap().receipt;
    intake::fast_forward(&lab.g, &work, &r.key, A).unwrap();
    assert_eq!(head(&linked), feature);
    assert_eq!(
        std::fs::read_to_string(linked.join("a.txt")).unwrap(),
        "feature version"
    );
    assert_eq!(git(&linked, &["status", "--porcelain"]), "");
    assert_eq!(head(&work), original);
    assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "one");
}

#[test]
fn dirty_checked_out_branch_is_rejected_with_each_changed_file() {
    let lab = Lab::ready();
    change(&lab);
    let p = back(&lab, &[A]);
    let work = clone_work(&lab);
    git(&work, &["checkout", "-qb", A]);
    std::fs::write(work.join("a.txt"), "staged").unwrap();
    git(&work, &["add", "a.txt"]);
    std::fs::write(work.join("a.txt"), "unstaged").unwrap();
    std::fs::write(work.join("untracked.txt"), "keep").unwrap();
    let r = receive(&lab, &work, &p.file).unwrap().receipt;
    let before = refs(&work);
    let err = intake::fast_forward(&lab.g, &work, &r.key, A).unwrap_err();
    assert!(
        matches!(&err, SyncError::Conflict(m) if m.contains("有未提交的修改") && m.contains("a.txt") && m.contains("untracked.txt")),
        "{err:?}"
    );
    assert_eq!(refs(&work), before);
    assert_eq!(git(&work, &["show", ":a.txt"]), "staged");
    assert_eq!(
        std::fs::read_to_string(work.join("a.txt")).unwrap(),
        "unstaged"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("untracked.txt")).unwrap(),
        "keep"
    );
}

#[test]
fn diverged_branch_cannot_fast_forward() {
    let lab = Lab::ready();
    change(&lab);
    let p = back(&lab, &[A]);
    let work = clone_work(&lab);
    git(&work, &["checkout", "-qb", A]);
    let local = commit(&work, "local.txt", "local only");
    let r = receive(&lab, &work, &p.file).unwrap().receipt;
    let before = refs(&work);
    let err = intake::fast_forward(&lab.g, &work, &r.key, A).unwrap_err();
    assert!(
        matches!(&err, SyncError::Conflict(m) if m.contains("已分叉")),
        "{err:?}"
    );
    assert_eq!(refs(&work), before);
    assert_eq!(head(&work), local);
    assert_eq!(git(&work, &["status", "--porcelain"]), "");
    assert_eq!(
        std::fs::read_to_string(work.join("local.txt")).unwrap(),
        "local only"
    );
}

#[test]
fn cleanup_after_push_deletes_only_selected_review_refs_and_keeps_receipt() {
    let lab = Lab::ready();
    let (ws, first) = change(&lab);
    let p = back(&lab, &[A]);
    let work = lab.path("work");
    let r = receive(&lab, &work, &p.file).unwrap().receipt;
    intake::fast_forward(&lab.g, &work, &r.key, A).unwrap();
    let plan = push::prepare(&lab.g, &work, &lab.in_mirror, &r.items[0].local, "main").unwrap();
    let pushed = push::execute(&lab.g, &lab.in_mirror, &plan.plan_id, false).unwrap();
    assert!(matches!(pushed, push::PushOutcome::Pushed { .. }));
    let second = commit(&ws, "a.txt", "second version");
    let next = back(&lab, &[A]);
    let other = receive(&lab, &work, &next.file).unwrap().receipt;
    assert_eq!(
        intake::cleanup(&lab.g, &work, &r.key).unwrap(),
        [r.items[0].local.clone()]
    );
    assert!(!git_raw(
        &work,
        &[
            "show-ref",
            "--verify",
            &format!("refs/heads/{}", r.items[0].local)
        ]
    )
    .status
    .success());
    assert_eq!(oid(&work, A), first);
    assert_eq!(oid(&work, &other.items[0].local), second);
    let before = refs(&work);
    let replay = receive(&lab, &work, &p.file).unwrap();
    assert!(replay.already);
    assert_eq!(replay.receipt.key, r.key);
    assert!(!replay.receipt.items[0].review_exists);
    assert_eq!(replay.receipt.items[0].state, ItemState::Pushed);
    assert_eq!(refs(&work), before);
}
