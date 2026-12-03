//! 完整离线循环：GitLab → 内网镜像 → 全量/增量包 → 外网镜像 → 开发仓库 → 工作区
//! → 回传包 → 内网接收 → 快进 → 推送确认 → GitLab。全部使用真实 git 与本地裸仓库。

use std::path::{Path, PathBuf};
use std::process::Command;

use git_offline_sync_lib::core::extranet::workspace::{
    self, Backend, BranchChoice, CreateWorkspace, Ctx,
};
use git_offline_sync_lib::core::extranet::{dev_repo, mirror_import, return_export};
use git_offline_sync_lib::core::git::{Git, LogEvent};
use git_offline_sync_lib::core::intranet::export::{self, ExportOutcome, ExportSpec};
use git_offline_sync_lib::core::intranet::{intake, push};
use git_offline_sync_lib::core::package::{self, Kind};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", text]);
    git(dir, &["rev-parse", "HEAD"])
}

fn exported(outcome: ExportOutcome) -> (String, Kind) {
    match outcome {
        ExportOutcome::Exported { file, kind, .. } => (file, kind),
        ExportOutcome::NothingToSync => panic!("expected a package"),
    }
}

#[test]
fn full_offline_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let d = |n: &str| -> PathBuf { root.path().join(n) };
    let log = |_: LogEvent| {};
    let g = Git::new(None, &log);

    // GitLab 与一个开发者克隆。
    let gitlab = d("gitlab.git");
    git(
        root.path(),
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            gitlab.to_str().unwrap(),
        ],
    );
    let seed = d("seed");
    git(
        root.path(),
        &[
            "clone",
            "-q",
            gitlab.to_str().unwrap(),
            seed.to_str().unwrap(),
        ],
    );
    git(&seed, &["checkout", "-qb", "main"]);
    commit(&seed, "a.txt", "one");
    git(&seed, &["push", "-q", "origin", "main"]);

    let url = gitlab.to_str().unwrap().to_string();
    let (in_mirror, in_transfer, work) = (d("in-mirror"), d("in-transfer"), d("work"));
    let (ex_mirror, ex_transfer, dev, ws_root) =
        (d("ex-mirror"), d("ex-transfer"), d("dev"), d("ws"));
    std::fs::create_dir_all(&in_transfer).unwrap();
    std::fs::create_dir_all(&ex_transfer).unwrap();

    // 内网：建镜像、导出全量包；无变化时不导出。
    export::create_mirror(&g, &url, &in_mirror).unwrap();
    let spec = ExportSpec {
        project: "demo",
        mainline: "main",
        mirror: &in_mirror,
        transfer: &in_transfer,
        fetch: true,
        force_full: false,
    };
    let (full, kind) = exported(export::export(&g, &spec).unwrap());
    assert_eq!(kind, Kind::Full);
    assert!(matches!(
        export::export(&g, &spec).unwrap(),
        ExportOutcome::NothingToSync
    ));

    // 外网：导入全量包并同步开发仓库。
    let carry = |file: &str, from: &Path, to: &Path| {
        for name in [file.to_string(), package::manifest_name(file)] {
            std::fs::copy(from.join(&name), to.join(&name)).unwrap();
        }
    };
    carry(&full, &in_transfer, &ex_transfer);
    mirror_import::import(&g, &ex_mirror, &ex_transfer.join(&full), "demo", None).unwrap();
    let id = dev_repo::Identity {
        name: "外网",
        email: "ext@example.com",
    };
    dev_repo::sync(&g, &dev, &ex_mirror, &id).unwrap();

    // 内网新提交 → 增量包；外网队列判定为“下一个”并导入。
    commit(&seed, "a.txt", "two");
    git(&seed, &["push", "-q", "origin", "main"]);
    let (incr, kind) = exported(export::export(&g, &spec).unwrap());
    assert_eq!(kind, Kind::Incr);
    carry(&incr, &in_transfer, &ex_transfer);
    let queue = mirror_import::queue(&g, &ex_mirror, &ex_transfer, "demo").unwrap();
    let next = queue.iter().find(|q| q.package.file == incr).unwrap();
    assert!(matches!(next.verdict, mirror_import::Verdict::Next));
    mirror_import::import(&g, &ex_mirror, &ex_transfer.join(&incr), "demo", None).unwrap();
    dev_repo::sync(&g, &dev, &ex_mirror, &id).unwrap();
    assert_eq!(
        git(&dev, &["rev-parse", "origin/main"]),
        git(&seed, &["rev-parse", "HEAD"])
    );

    // 外网：worktree 工作区里开发，导出回传包。
    let ctx = Ctx {
        dev: &dev,
        root: &ws_root,
        project: "demo",
        mainline: "main",
        ovnfs: None,
    };
    let ws = workspace::create(
        &g,
        &ctx,
        &CreateWorkspace {
            name: "feat".into(),
            backend: Backend::Worktree,
            branch: BranchChoice::New {
                branch: "feature/x".into(),
                base: "main".into(),
            },
        },
    )
    .unwrap();
    let ws_dir = PathBuf::from(&ws.path);
    let feature = commit(&ws_dir, "b.txt", "feature");
    let branches = return_export::branches(&g, &dev, "main", None, false).unwrap();
    assert_eq!(
        branches
            .iter()
            .map(|b| b.branch.as_str())
            .collect::<Vec<_>>(),
        ["feature/x"]
    );
    let back = return_export::export(
        &g,
        &return_export::ReturnSpec {
            project: "demo",
            mirror: &ex_mirror,
            dev: &dev,
            transfer: &ex_transfer,
            branches: &["feature/x".into()],
        },
    )
    .unwrap();
    assert_eq!(back.seq, 1);

    // 内网：接收回传（工作仓库自动克隆），重复接收幂等，快进本地分支。
    carry(&back.file, &ex_transfer, &in_transfer);
    let ispec = intake::IntakeSpec {
        project: "demo",
        mainline: "main",
        gitlab_url: &url,
        work: &work,
        mirror: &in_mirror,
    };
    let received = intake::import(&g, &ispec, &in_transfer.join(&back.file)).unwrap();
    assert!(!received.already);
    let item = &received.receipt.items[0];
    assert_eq!(item.local, "review/1/feature/x");
    assert!(
        intake::import(&g, &ispec, &in_transfer.join(&back.file))
            .unwrap()
            .already
    );
    intake::fast_forward(&g, &work, &received.receipt.key, "feature/x").unwrap();
    assert_eq!(git(&work, &["rev-parse", "feature/x"]), feature);

    // 推送确认：接收分支推到原分支名，结果核实，并记录已推送。
    let plan = push::prepare(&g, &work, &in_mirror, &item.local, "main").unwrap();
    assert_eq!(plan.target_ref, "refs/heads/feature/x");
    assert!(!plan.non_fast_forward);
    assert_eq!(plan.commits.len(), 1);
    let outcome = push::execute(&g, &in_mirror, &plan.plan_id, false).unwrap();
    assert!(matches!(outcome, push::PushOutcome::Pushed { .. }));
    assert_eq!(
        git(&gitlab, &["rev-parse", "refs/heads/feature/x"]),
        feature
    );
    // 计划一次性有效。
    assert!(push::execute(&g, &in_mirror, &plan.plan_id, false).is_err());
    let listed = intake::list(&g, &work).unwrap();
    assert_eq!(listed[0].items[0].state, intake::ItemState::Pushed);

    // 清理接收分支，记录保留。
    let removed = intake::cleanup(&g, &work, &received.receipt.key).unwrap();
    assert_eq!(removed, ["review/1/feature/x"]);
    assert!(
        intake::import(&g, &ispec, &in_transfer.join(&back.file))
            .unwrap()
            .already
    );
}
