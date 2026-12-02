//! 操作安全（operation-safety）：引用事务、跨进程仓库锁、损坏的同步记录、单操作槽位与取消。

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use git_offline_sync_lib::core::error::SyncError;
use git_offline_sync_lib::core::git::refs::{self, RefUpdate};
use git_offline_sync_lib::core::git::{repo, Git, LogEvent, LogKind, OperationRegistry};
use git_offline_sync_lib::core::intranet::export::{self, ExportOutcome, ExportSpec};
use git_offline_sync_lib::core::package;
use git_offline_sync_lib::core::store::{self, OperationLock};

use support::{commit, git, git_raw, quiet, Remote};

const LOCK_ENV: &str = "OFFLINE_SYNC_TEST_HOLD_LOCK";
const LOCKED: &str = "OFFLINE-SYNC-LOCK-ACQUIRED";

/// 普通仓库：`main` 上两个提交，`a`、`b` 指向第一个提交。返回 (c1, c2)。
fn repo_with_branches(dir: &Path) -> (String, String) {
    git(dir, &["init", "-q", "-b", "main"]);
    let c1 = commit(dir, "f.txt", "one");
    let c2 = commit(dir, "f.txt", "two");
    git(dir, &["branch", "a", &c1]);
    git(dir, &["branch", "b", &c1]);
    (c1, c2)
}

fn heads(g: &Git, dir: &Path) -> std::collections::BTreeMap<String, String> {
    repo::list_refs(g, dir, &["refs/heads"]).unwrap()
}

#[test]
fn ref_transaction_with_stale_old_value_changes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let g = quiet();
    let dir = root.path();
    let (c1, c2) = repo_with_branches(dir);
    // 计划基于当前引用；之后外部程序移动了 b。
    let plan = vec![
        RefUpdate {
            name: "refs/heads/a".into(),
            old: Some(c1.clone()),
            new: Some(c2.clone()),
        },
        RefUpdate {
            name: "refs/heads/b".into(),
            old: Some(c1.clone()),
            new: Some(c2.clone()),
        },
        RefUpdate {
            name: "refs/heads/c".into(),
            old: None,
            new: Some(c2.clone()),
        },
    ];
    git(dir, &["update-ref", "refs/heads/b", &c2, &c1]);
    let before = heads(&g, dir);

    assert!(refs::apply(&g, dir, &plan, &|| Ok(())).is_err());
    assert_eq!(
        heads(&g, dir),
        before,
        "no ref of the failed transaction may change"
    );

    // 引用在计划后被外部创建：create 也必须失败。
    git(dir, &["update-ref", "refs/heads/c", &c1]);
    let create = [RefUpdate {
        name: "refs/heads/c".into(),
        old: None,
        new: Some(c2.clone()),
    }];
    assert!(refs::apply(&g, dir, &create, &|| Ok(())).is_err());
    assert_eq!(git(dir, &["rev-parse", "refs/heads/c"]), c1);
}

#[test]
fn ref_transaction_holds_locks_during_validation_and_aborts_on_failure() {
    let root = tempfile::tempdir().unwrap();
    let g = quiet();
    let dir = root.path();
    let (c1, c2) = repo_with_branches(dir);
    let plan = vec![
        RefUpdate {
            name: "refs/heads/a".into(),
            old: Some(c1.clone()),
            new: Some(c2.clone()),
        },
        RefUpdate {
            name: "refs/heads/b".into(),
            old: Some(c1.clone()),
            new: None,
        },
    ];
    let before = heads(&g, dir);
    let external_move_failed = std::sync::atomic::AtomicBool::new(false);
    let result = refs::apply(&g, dir, &plan, &|| {
        // 外部程序在校验期间试图移动事务中的分支：引用已被锁住。
        let out = git_raw(dir, &["update-ref", "refs/heads/b", &c2]);
        external_move_failed.store(!out.status.success(), std::sync::atomic::Ordering::SeqCst);
        Err(SyncError::Conflict("校验发现引用已变化".into()))
    });
    assert!(matches!(result, Err(SyncError::Conflict(m)) if m.contains("引用已变化")));
    assert!(external_move_failed.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(heads(&g, dir), before);

    // 中止后锁已释放，用同样的计划可以正常提交。
    refs::apply(&g, dir, &plan, &|| Ok(())).unwrap();
    let after = heads(&g, dir);
    assert_eq!(after.get("refs/heads/a"), Some(&c2));
    assert!(!after.contains_key("refs/heads/b"));
}

/// 子进程：持有锁直到 stdin 关闭或被杀死。只由 `lock_held_by_other_process_*` 启动。
#[test]
#[ignore = "helper process for cross-process lock tests"]
fn lock_holder_child() {
    let Some(dir) = std::env::var_os(LOCK_ENV) else {
        return;
    };
    let _lock = OperationLock::acquire(Path::new(&dir)).unwrap();
    println!("{LOCKED}");
    std::io::stdout().flush().unwrap();
    let mut sink = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut sink);
}

fn spawn_holder(dir: &Path) -> Child {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "lock_holder_child",
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LOCK_ENV, dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let locked = lines
        .by_ref()
        .map_while(|l| l.ok())
        .any(|l| l.contains(LOCKED));
    assert!(locked, "child process did not acquire the lock");
    // 继续读空子进程的输出，避免它写已关闭的管道。
    std::thread::spawn(move || lines.for_each(drop));
    child
}

#[test]
fn operation_lock_is_exclusive_within_a_process() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("同步 目录").join("mirror");
    let first = OperationLock::acquire(&dir).unwrap();
    assert!(matches!(
        OperationLock::acquire(&dir),
        Err(SyncError::Conflict(_))
    ));
    // 其他仓库不受影响。
    let _other = OperationLock::acquire(&root.path().join("other")).unwrap();
    drop(first);
    let _again = OperationLock::acquire(&dir).unwrap();
}

#[test]
fn lock_held_by_other_process_blocks_until_it_exits() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("mirror");
    std::fs::create_dir_all(&dir).unwrap();

    let mut child = spawn_holder(&dir);
    assert!(matches!(
        OperationLock::acquire(&dir),
        Err(SyncError::Conflict(_))
    ));
    // 正常结束释放锁。
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    drop(OperationLock::acquire(&dir).unwrap());

    // 进程异常退出时由操作系统释放锁，锁文件残留不影响后续操作。
    let mut child = spawn_holder(&dir);
    assert!(matches!(
        OperationLock::acquire(&dir),
        Err(SyncError::Conflict(_))
    ));
    child.kill().unwrap();
    child.wait().unwrap();
    drop(OperationLock::acquire(&dir).unwrap());
}

struct Intranet {
    _root: tempfile::TempDir,
    remote: Remote,
    mirror: std::path::PathBuf,
    transfer: std::path::PathBuf,
}

impl Intranet {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let remote = Remote::new(root.path());
        let mirror = root.path().join("mirror");
        let transfer = root.path().join("transfer");
        export::create_mirror(&quiet(), &remote.url(), &mirror).unwrap();
        Intranet {
            _root: root,
            remote,
            mirror,
            transfer,
        }
    }

    fn spec(&self) -> ExportSpec<'_> {
        ExportSpec {
            project: "demo",
            mainline: "main",
            mirror: &self.mirror,
            transfer: &self.transfer,
            fetch: true,
            force_full: false,
        }
    }

    fn packages(&self) -> Vec<String> {
        package::list(&self.transfer)
            .unwrap()
            .into_iter()
            .map(|p| p.file)
            .collect()
    }
}

#[test]
fn export_refused_while_another_process_holds_the_mirror() {
    let lab = Intranet::new();
    let mut child = spawn_holder(&lab.mirror);
    let err = export::export(&quiet(), &lab.spec()).unwrap_err();
    assert!(matches!(err, SyncError::Conflict(_)), "{err:?}");
    assert!(lab.packages().is_empty());
    assert!(export::load_state(&lab.mirror).unwrap().is_none());
    drop(child.stdin.take());
    child.wait().unwrap();
    assert!(matches!(
        export::export(&quiet(), &lab.spec()).unwrap(),
        ExportOutcome::Exported { .. }
    ));
}

#[test]
fn corrupt_state_file_is_reported_with_path_and_never_reset() {
    let lab = Intranet::new();
    let g = quiet();
    export::export(&g, &lab.spec()).unwrap();
    lab.remote.push_commit("main", "a.txt", "two");
    export::export(&g, &lab.spec()).unwrap(); // 第二次写入留下 .bak
    let path = export::state_path(&lab.mirror);
    let broken = b"{\"repoId\": \"truncated".to_vec();
    std::fs::write(&path, &broken).unwrap();
    lab.remote.push_commit("main", "a.txt", "three");
    let listed = lab.packages();

    let err = export::export(&g, &lab.spec()).unwrap_err();
    let SyncError::Invalid(message) = &err else {
        panic!("{err:?}")
    };
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(
        message.contains(".bak"),
        "backup location missing: {message}"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        broken,
        "corrupt file must not be overwritten"
    );
    assert_eq!(lab.packages(), listed);

    // 低层接口同样拒绝，而不是当作“没有记录”。
    assert!(matches!(
        store::read_json_opt::<serde_json::Value>(&path),
        Err(SyncError::Invalid(m)) if m.contains("状态文件损坏")
    ));
}

#[test]
fn registry_allows_one_operation_and_cancel_reaches_git() {
    let registry = OperationRegistry::default();
    let guard = registry.start().unwrap();
    assert!(matches!(registry.start(), Err(SyncError::Busy)));
    let id = registry.active_id().unwrap();

    let log = |_: LogEvent| {};
    let g = Git::new(None, &log).with_control(guard.control.clone());
    let dir = tempfile::tempdir().unwrap();
    g.check_cancelled().unwrap();
    assert!(registry.cancel(id));
    assert!(matches!(g.check_cancelled(), Err(SyncError::Cancelled)));
    // 取消后不会再启动新的 Git 子命令。
    assert!(matches!(
        g.run(dir.path(), vec!["init".into(), "-q".into()]),
        Err(SyncError::Cancelled)
    ));
    assert!(!dir.path().join(".git").exists());
    // 取消不释放槽位；操作结束（guard 释放）后才能开始下一个。
    assert!(matches!(registry.start(), Err(SyncError::Busy)));
    drop(guard);
    assert!(registry.active_id().is_none());
    let next = registry.start().unwrap();
    assert!(
        !registry.cancel(id),
        "stale id must not cancel the new operation"
    );
    assert!(!next.control.is_cancelled());
}

#[test]
fn cancel_during_bundle_creation_publishes_nothing() {
    let lab = Intranet::new();
    export::export(&quiet(), &lab.spec()).unwrap();
    let state = export::load_state(&lab.mirror).unwrap().unwrap();
    lab.remote.push_commit("main", "a.txt", "two");

    let registry = OperationRegistry::default();
    let guard = registry.start().unwrap();
    let control = guard.control.clone();
    let log = move |e: LogEvent| {
        if matches!(e.kind, LogKind::Cmd) && e.text.contains("bundle create") {
            control.cancel();
        }
    };
    let g = Git::new(None, &log).with_control(guard.control.clone());
    assert!(matches!(
        export::export(&g, &lab.spec()),
        Err(SyncError::Cancelled)
    ));
    drop(guard);

    assert_eq!(lab.packages(), std::slice::from_ref(&state.payload));
    let leftovers: Vec<_> = std::fs::read_dir(&lab.transfer)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with('.') && !n.ends_with(".lock"))
        .collect();
    assert!(leftovers.is_empty(), "staging left behind: {leftovers:?}");
    assert_eq!(export::load_state(&lab.mirror).unwrap(), Some(state));

    // 再次导出仍使用下一个序号。
    match export::export(&quiet(), &lab.spec()).unwrap() {
        ExportOutcome::Exported { seq, .. } => assert_eq!(seq, 2),
        ExportOutcome::NothingToSync => panic!("expected a package"),
    }
}
