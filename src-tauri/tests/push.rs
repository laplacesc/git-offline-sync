//! 推送确认（push-confirmation）：冻结计划、一次性、执行前重校验、显式 lease、
//! 非快进确认、origin 配置拒绝、取消与无法核实。

#[path = "support/lab.rs"]
mod lab;
mod support;

use std::path::{Path, PathBuf};

use git_offline_sync_lib::core::error::SyncError;
#[cfg(unix)]
use git_offline_sync_lib::core::git::OperationRegistry;
use git_offline_sync_lib::core::git::{Git, LogEvent, LogKind};
use git_offline_sync_lib::core::intranet::push::{PushOutcome, PushPlan};
use git_offline_sync_lib::core::intranet::{intake, push};

use lab::Lab;
use support::{commit, git, git_raw};

const A: &str = "feature/a";

/// GitLab + 内网镜像 + 从 GitLab 克隆的工作仓库（在 `feature/a` 上）。
fn setup() -> (Lab, PathBuf) {
    let lab = Lab::new();
    let work = lab.path("work 工作");
    intake::ensure_work_repo(&lab.g, &lab.remote.url(), &work, &lab.in_mirror).unwrap();
    git(&work, &["checkout", "-qb", A]);
    (lab, work)
}

fn prepare(lab: &Lab, work: &Path, branch: &str) -> Result<PushPlan, SyncError> {
    push::prepare(&lab.g, work, &lab.in_mirror, branch, "main")
}

fn execute(lab: &Lab, plan: &PushPlan, force: bool) -> Result<PushOutcome, SyncError> {
    push::execute(&lab.g, &lab.in_mirror, &plan.plan_id, force)
}

fn remote_oid(bare: &Path, branch: &str) -> Option<String> {
    let out = git_raw(
        bare,
        &[
            "rev-parse",
            "--verify",
            "-q",
            &format!("refs/heads/{branch}"),
        ],
    );
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// GitLab 上由另一个开发者推进 `branch`。
fn someone_else_pushes(lab: &Lab, branch: &str, text: &str) -> String {
    lab.remote.push_commit(branch, "other.txt", text)
}

fn assert_stale(result: Result<PushOutcome, SyncError>) {
    let err = result.unwrap_err();
    assert!(
        matches!(&err, SyncError::Stale(m) if m.contains("重新检查")),
        "{err:?}"
    );
}

#[cfg(unix)]
fn hook(bare: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = bare.join("hooks").join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', r"'\''"))
}

#[test]
fn push_to_new_branch_is_verified_without_tags_and_plan_is_one_shot() {
    let (lab, work) = setup();
    let first = commit(&work, "b.txt", "first change");
    let source = commit(&work, "b.txt", "second change");
    git(&work, &["tag", "-a", "v-local", "-m", "local tag"]);
    git(&work, &["config", "push.followTags", "true"]);

    let plan = prepare(&lab, &work, A).unwrap();
    assert_eq!(plan.target_ref, "refs/heads/feature/a");
    assert_eq!(plan.source_oid, source);
    assert_eq!(plan.remote_oid, None);
    assert!(!plan.non_fast_forward);
    assert_eq!(plan.remote_url, lab.remote.url());
    let shas: Vec<&str> = plan.commits.iter().map(|c| c.sha.as_str()).collect();
    assert_eq!(shas.len(), 2, "commits relative to origin/main");
    assert!(shas.contains(&first.as_str()) && shas.contains(&source.as_str()));
    assert!(plan
        .commits
        .iter()
        .any(|c| c.subject == "second change" && c.author == "t"));
    assert_eq!(
        remote_oid(&lab.remote.bare, A),
        None,
        "prepare must not push"
    );

    let outcome = execute(&lab, &plan, false).unwrap();
    match &outcome {
        PushOutcome::Pushed {
            target,
            branch,
            from,
            to,
            commits,
        } => {
            assert_eq!(target, "refs/heads/feature/a");
            assert_eq!(branch, A);
            assert_eq!(*from, None, "new remote branch has no previous value");
            assert_eq!(*to, source);
            assert_eq!(*commits, 2);
        }
        other => panic!("expected pushed, got {other:?}"),
    }
    assert_eq!(
        remote_oid(&lab.remote.bare, A).as_deref(),
        Some(source.as_str())
    );
    assert!(
        git(&lab.remote.bare, &["tag", "-l"]).is_empty(),
        "tags must not be pushed"
    );
    // 仓库配置中没有留下临时 remote。
    assert_eq!(git(&work, &["remote"]), "origin");

    // 计划只能执行一次；再执行不会重复推送。
    assert!(matches!(
        execute(&lab, &plan, false),
        Err(SyncError::Stale(_))
    ));
    assert!(matches!(
        execute(&lab, &plan, true),
        Err(SyncError::Stale(_))
    ));
}

#[test]
fn push_to_existing_branch_lists_only_new_commits() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "first");
    let plan = prepare(&lab, &work, A).unwrap();
    execute(&lab, &plan, false).unwrap();
    let old = remote_oid(&lab.remote.bare, A).unwrap();
    let new = commit(&work, "b.txt", "second");

    let plan = prepare(&lab, &work, A).unwrap();
    assert_eq!(plan.remote_oid.as_deref(), Some(old.as_str()));
    assert!(!plan.non_fast_forward);
    assert_eq!(
        plan.commits
            .iter()
            .map(|c| c.sha.clone())
            .collect::<Vec<_>>(),
        std::slice::from_ref(&new)
    );
    assert!(matches!(
        execute(&lab, &plan, false).unwrap(),
        PushOutcome::Pushed { from: Some(f), to, commits: 1, .. } if f == old && to == new
    ));
    assert_eq!(remote_oid(&lab.remote.bare, A), Some(new));

    // 已是该提交时不生成计划。
    let err = prepare(&lab, &work, A).unwrap_err();
    assert!(
        matches!(&err, SyncError::Conflict(m) if m.contains("无需推送")),
        "{err:?}"
    );
}

#[test]
fn discarded_plan_cannot_be_executed() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "x");
    let plan = prepare(&lab, &work, A).unwrap();
    push::discard(&plan.plan_id);
    assert!(matches!(
        execute(&lab, &plan, false),
        Err(SyncError::Stale(_))
    ));
    assert_eq!(remote_oid(&lab.remote.bare, A), None);
}

#[test]
fn source_branch_moved_after_prepare_is_stale() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "planned");
    let plan = prepare(&lab, &work, A).unwrap();
    commit(&work, "b.txt", "added in a terminal");
    assert_stale(execute(&lab, &plan, false));
    assert_eq!(remote_oid(&lab.remote.bare, A), None);
    // 失效的计划也已被消耗。
    assert!(matches!(
        execute(&lab, &plan, false),
        Err(SyncError::Stale(_))
    ));
}

#[test]
fn push_configuration_changed_after_prepare_is_stale() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "planned");
    let plan = prepare(&lab, &work, A).unwrap();
    git(&work, &["config", "push.default", "nothing"]);
    assert_stale(execute(&lab, &plan, false));
    assert_eq!(remote_oid(&lab.remote.bare, A), None);
}

#[test]
fn remote_moved_or_deleted_after_prepare_is_stale() {
    for delete in [false, true] {
        let (lab, work) = setup();
        let base = someone_else_pushes(&lab, A, "remote base");
        git(&work, &["fetch", "-q", "origin"]);
        git(&work, &["reset", "-q", "--hard", &format!("origin/{A}")]);
        commit(&work, "b.txt", "mine");
        let plan = prepare(&lab, &work, A).unwrap();
        assert_eq!(plan.remote_oid.as_deref(), Some(base.as_str()));

        let expected = if delete {
            git(&lab.remote.seed, &["push", "-q", "origin", "--delete", A]);
            None
        } else {
            Some(someone_else_pushes(&lab, A, "moved after plan"))
        };
        assert_stale(execute(&lab, &plan, true));
        assert_eq!(remote_oid(&lab.remote.bare, A), expected);
    }
}

#[test]
fn non_fast_forward_requires_explicit_force_and_overwrites_with_lease() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "mine");
    let theirs = someone_else_pushes(&lab, A, "theirs");
    // 工作仓库从未拉取过对方的提交：准备时需取得远程对象来判断关系。
    assert!(!git_raw(&work, &["cat-file", "-e", &theirs])
        .status
        .success());

    let plan = prepare(&lab, &work, A).unwrap();
    assert!(plan.non_fast_forward);
    assert_eq!(plan.remote_oid.as_deref(), Some(theirs.as_str()));
    let err = execute(&lab, &plan, false).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("force-with-lease")),
        "{err:?}"
    );
    assert_eq!(
        remote_oid(&lab.remote.bare, A).as_deref(),
        Some(theirs.as_str())
    );

    let plan = prepare(&lab, &work, A).unwrap();
    let outcome = execute(&lab, &plan, true).unwrap();
    assert!(matches!(outcome, PushOutcome::Pushed { .. }), "{outcome:?}");
    assert_eq!(remote_oid(&lab.remote.bare, A), Some(plan.source_oid));
}

/// 在执行前的远程重校验之后、`git push` 启动之前移动远程分支：只有显式 lease 能挡住。
fn race_push(lab: &Lab, plan: &PushPlan, force: bool, moved_to: Option<String>) -> PushOutcome {
    let seed = lab.remote.seed.clone();
    let target = plan.target_ref.clone();
    let log = move |e: LogEvent| {
        if e.kind == LogKind::Cmd && e.text.contains(" push ") {
            let refspec = match &moved_to {
                Some(oid) => format!("{oid}:{target}"),
                None => format!(":{target}"),
            };
            git(&seed, &["push", "-q", "-f", "origin", &refspec]);
        }
    };
    let g = Git::new(None, &log);
    push::execute(&g, &lab.in_mirror, &plan.plan_id, force).unwrap()
}

#[test]
fn lease_rejects_remote_created_between_check_and_push() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "mine");
    let plan = prepare(&lab, &work, A).unwrap();
    assert_eq!(plan.remote_oid, None);
    let other = git(&lab.remote.seed, &["rev-parse", "HEAD"]);

    let outcome = race_push(&lab, &plan, false, Some(other.clone()));
    assert!(
        matches!(&outcome, PushOutcome::Unknown { remote_oid: Some(r), .. } if *r == other),
        "{outcome:?}"
    );
    assert_eq!(
        remote_oid(&lab.remote.bare, A),
        Some(other),
        "lease must keep the new remote branch"
    );
}

#[test]
fn forced_push_lease_rejects_remote_moved_or_deleted_between_check_and_push() {
    for delete in [false, true] {
        let (lab, work) = setup();
        commit(&work, "b.txt", "mine");
        let theirs = someone_else_pushes(&lab, A, "theirs");
        let plan = prepare(&lab, &work, A).unwrap();
        assert!(plan.non_fast_forward);
        let moved = (!delete).then(|| commit(&lab.remote.seed, "other.txt", "moved during push"));

        let outcome = race_push(&lab, &plan, true, moved.clone());
        assert!(
            matches!(&outcome, PushOutcome::Unknown { remote_oid, .. } if *remote_oid == moved),
            "{outcome:?}"
        );
        let now = remote_oid(&lab.remote.bare, A);
        assert_eq!(
            now, moved,
            "forced push must not overwrite or recreate the moved branch"
        );
        assert_ne!(now.as_deref(), Some(theirs.as_str()));
    }
}

#[test]
fn origin_with_push_refspec_is_rejected() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "x");
    git(
        &work,
        &["config", "remote.origin.push", "refs/heads/*:refs/heads/*"],
    );
    let err = prepare(&lab, &work, A).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("push refspec")),
        "{err:?}"
    );
}

#[test]
fn origin_with_multiple_urls_is_rejected() {
    for push_url in [false, true] {
        let (lab, work) = setup();
        commit(&work, "b.txt", "x");
        let extra = lab.path("other.git");
        git(
            lab.root.path(),
            &["init", "-q", "--bare", extra.to_str().unwrap()],
        );
        if push_url {
            git(
                &work,
                &["remote", "set-url", "--push", "origin", &lab.remote.url()],
            );
            git(
                &work,
                &[
                    "remote",
                    "set-url",
                    "--add",
                    "--push",
                    "origin",
                    extra.to_str().unwrap(),
                ],
            );
        } else {
            git(
                &work,
                &[
                    "remote",
                    "set-url",
                    "--add",
                    "origin",
                    extra.to_str().unwrap(),
                ],
            );
        }
        let err = prepare(&lab, &work, A).unwrap_err();
        assert!(
            matches!(&err, SyncError::Invalid(m) if m.contains("只有一个")),
            "{err:?}"
        );
        assert!(git(&extra, &["for-each-ref"]).is_empty());
    }
}

#[test]
fn origin_pointing_at_a_mirror_is_rejected() {
    let lab = Lab::ready();
    let work = lab.path("work");
    intake::ensure_work_repo(&lab.g, &lab.remote.url(), &work, &lab.in_mirror).unwrap();
    git(&work, &["checkout", "-qb", A]);
    commit(&work, "b.txt", "x");
    let mirrors = [
        lab.in_mirror.display().to_string(),
        format!("file://{}", lab.in_mirror.display()),
        lab.ex_mirror.display().to_string(),
    ];
    for url in mirrors {
        git(&work, &["remote", "set-url", "origin", &url]);
        let err = prepare(&lab, &work, A).unwrap_err();
        assert!(
            matches!(&err, SyncError::Invalid(m) if m.contains("镜像")),
            "{url}: {err:?}"
        );
    }
    assert_eq!(
        git(&lab.in_mirror, &["for-each-ref", "refs/heads/feature"]),
        ""
    );
    assert_eq!(
        git(&lab.ex_mirror, &["for-each-ref", "refs/heads/feature"]),
        ""
    );
}

#[cfg(unix)]
#[test]
fn cancelled_push_that_server_accepted_is_reported_as_pushed() {
    let (lab, work) = setup();
    let source = commit(&work, "b.txt", "x");
    let marker = lab.path("accepted");
    hook(
        &lab.remote.bare,
        "post-receive",
        &format!("touch {}\nsleep 60", sh_quote(&marker)),
    );
    let plan = prepare(&lab, &work, A).unwrap();

    let registry = OperationRegistry::default();
    let guard = registry.start().unwrap();
    let control = guard.control.clone();
    static LOG: fn(LogEvent) = |_| {};
    let g = Git::new(None, &LOG).with_control(guard.control.clone());
    let started = std::time::Instant::now();
    let outcome = std::thread::scope(|s| {
        s.spawn(|| {
            while !marker.exists() {
                assert!(
                    started.elapsed().as_secs() < 30,
                    "server never accepted the push"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            control.cancel();
        });
        push::execute(&g, &lab.in_mirror, &plan.plan_id, false).unwrap()
    });
    assert!(
        started.elapsed().as_secs() < 30,
        "cancellation must stop the hanging push"
    );
    assert!(control.is_cancelled());
    assert!(matches!(outcome, PushOutcome::Pushed { .. }), "{outcome:?}");
    assert_eq!(remote_oid(&lab.remote.bare, A), Some(source));
}

#[cfg(unix)]
#[test]
fn cancelled_before_push_starts_pushes_nothing() {
    let (lab, work) = setup();
    commit(&work, "b.txt", "x");
    let plan = prepare(&lab, &work, A).unwrap();
    let registry = OperationRegistry::default();
    let guard = registry.start().unwrap();
    guard.control.cancel();
    static LOG: fn(LogEvent) = |_| {};
    let g = Git::new(None, &LOG).with_control(guard.control.clone());
    assert!(matches!(
        push::execute(&g, &lab.in_mirror, &plan.plan_id, false),
        Err(SyncError::Cancelled)
    ));
    assert_eq!(remote_oid(&lab.remote.bare, A), None);
}

#[cfg(unix)]
#[test]
fn unreachable_remote_after_push_is_reported_as_unknown() {
    let (lab, work) = setup();
    let source = commit(&work, "b.txt", "x");
    let gone = lab.path("gitlab-gone.git");
    // 服务器接受更新后变得不可达。
    hook(
        &lab.remote.bare,
        "post-receive",
        &format!("mv {} {}", sh_quote(&lab.remote.bare), sh_quote(&gone)),
    );
    let plan = prepare(&lab, &work, A).unwrap();
    let outcome = execute(&lab, &plan, false).unwrap();
    match outcome {
        PushOutcome::Unknown {
            branch,
            remote_oid: r,
            detail,
        } => {
            assert_eq!(branch, A);
            assert_eq!(r, None);
            assert!(detail.contains("推送可能已经生效"), "{detail}");
        }
        other => panic!("expected unknown, got {other:?}"),
    }
    assert_eq!(
        remote_oid(&gone, A),
        Some(source),
        "the push did take effect"
    );
}
