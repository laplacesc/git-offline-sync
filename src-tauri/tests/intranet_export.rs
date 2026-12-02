//! 内网导出（intranet-export）：建立镜像、拉取、全量/增量、引用变化退回全量、
//! 无变化、项目身份、同步记录丢失与标签。

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use git_offline_sync_lib::core::error::SyncError;
use git_offline_sync_lib::core::git::repo;
use git_offline_sync_lib::core::intranet::export::{
    self, ExportOutcome, ExportSpec, IntranetState,
};
use git_offline_sync_lib::core::package::{self, Kind, Manifest};

use support::{commit, git, git_raw, quiet, Remote};

struct Exported {
    file: String,
    kind: Kind,
    seq: u32,
    series: String,
    tags: u32,
    new_series: bool,
    warnings: Vec<String>,
}

struct Intranet {
    root: tempfile::TempDir,
    remote: Remote,
    mirror: PathBuf,
    transfer: PathBuf,
}

impl Intranet {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let remote = Remote::new(root.path());
        let mirror = root.path().join("mirror");
        let transfer = root.path().join("transfer");
        std::fs::create_dir_all(&transfer).unwrap();
        export::create_mirror(&quiet(), &remote.url(), &mirror).unwrap();
        Intranet {
            root,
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

    fn try_export(&self) -> Result<ExportOutcome, SyncError> {
        export::export(&quiet(), &self.spec())
    }

    fn export(&self) -> Exported {
        match self.try_export().unwrap() {
            ExportOutcome::Exported {
                file,
                kind,
                seq,
                series,
                tags,
                new_series,
                warnings,
                ..
            } => Exported {
                file,
                kind,
                seq,
                series,
                tags,
                new_series,
                warnings,
            },
            ExportOutcome::NothingToSync => panic!("expected a package"),
        }
    }

    fn state(&self) -> Option<IntranetState> {
        export::load_state(&self.mirror).unwrap()
    }

    fn manifest(&self, file: &str) -> Manifest {
        Manifest::read(&self.transfer.join(package::manifest_name(file))).unwrap()
    }

    fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.transfer)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.ends_with(".lock"))
            .collect();
        v.sort();
        v
    }

    fn gitlab_refs(&self) -> BTreeMap<String, String> {
        repo::public_refs(&quiet(), &self.remote.bare).unwrap()
    }
}

/// 外网侧的最小模拟：按顺序把包 fetch 进一个空的裸仓库。
fn apply_bundles(root: &Path, transfer: &Path, files: &[&str]) -> PathBuf {
    let target = root.join("replay.git");
    if !target.exists() {
        git(root, &["init", "-q", "--bare", target.to_str().unwrap()]);
    }
    for f in files {
        let bundle = transfer.join(f);
        git(
            &target,
            &[
                "fetch",
                "-q",
                "--prune",
                bundle.to_str().unwrap(),
                "+refs/*:refs/*",
            ],
        );
    }
    target
}

fn bundle_prerequisites(repo: &Path, bundle: &Path) -> Vec<String> {
    let out = git(repo, &["bundle", "verify", bundle.to_str().unwrap()]);
    let mut lines = out.lines();
    let mut prereqs = Vec::new();
    while let Some(l) = lines.next() {
        if l.contains("requires") {
            for p in lines.by_ref() {
                match p.split_whitespace().next() {
                    Some(oid) if oid.len() == 40 => prereqs.push(oid.to_string()),
                    _ => break,
                }
            }
            break;
        }
    }
    prereqs
}

#[test]
fn create_mirror_from_gitlab_reports_counts() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    remote.push_commit("feature/a", "b.txt", "b");
    git(&remote.seed, &["tag", "v1"]);
    git(&remote.seed, &["push", "-q", "origin", "v1"]);
    let mirror = root.path().join("中文 目录").join("mirror");

    let status = export::create_mirror(&quiet(), &remote.url(), &mirror).unwrap();
    assert!(status.ready);
    assert_eq!((status.branches, status.tags), (2, 1));
    assert!(status.last_export.is_none());
    assert_eq!(git(&mirror, &["rev-parse", "--is-bare-repository"]), "true");
    assert_eq!(
        git(&mirror, &["rev-parse", "refs/heads/feature/a"]),
        git(&remote.seed, &["rev-parse", "HEAD"])
    );
}

#[test]
fn non_empty_mirror_directory_is_rejected_untouched() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let mirror = root.path().join("mirror");
    std::fs::create_dir_all(&mirror).unwrap();
    std::fs::write(mirror.join("keep.txt"), "mine").unwrap();

    let err = export::create_mirror(&quiet(), &remote.url(), &mirror).unwrap_err();
    assert!(
        matches!(&err, SyncError::Conflict(m) if m.contains("已有内容")),
        "{err:?}"
    );
    let entries: Vec<_> = std::fs::read_dir(&mirror)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["keep.txt"]);
    assert_eq!(
        std::fs::read_to_string(mirror.join("keep.txt")).unwrap(),
        "mine"
    );

    // 已经是镜像的目录同样不会被重新克隆覆盖。
    let lab = Intranet::new();
    assert!(matches!(
        export::create_mirror(&quiet(), &lab.remote.url(), &lab.mirror),
        Err(SyncError::Conflict(_))
    ));
}

#[test]
fn fetch_failure_aborts_without_package_or_state_change() {
    let lab = Intranet::new();
    let first = lab.export();
    let state = lab.state().unwrap();
    let files = lab.files();
    lab.remote.push_commit("main", "a.txt", "two");
    std::fs::rename(&lab.remote.bare, lab.root.path().join("gone.git")).unwrap();

    let err = lab.try_export().unwrap_err();
    assert!(matches!(err, SyncError::Git { .. }), "{err:?}");
    assert_eq!(lab.files(), files);
    assert_eq!(lab.state().unwrap(), state);
    assert_eq!(state.payload, first.file);

    // 恢复后继续 #2。
    std::fs::rename(lab.root.path().join("gone.git"), &lab.remote.bare).unwrap();
    let second = lab.export();
    assert_eq!((second.seq, second.kind), (2, Kind::Incr));
}

#[test]
fn first_export_is_full_and_carries_every_public_ref() {
    let lab = Intranet::new();
    lab.remote.push_commit("feature/a", "b.txt", "b");
    git(&lab.remote.seed, &["tag", "-a", "v1", "-m", "release"]);
    git(&lab.remote.seed, &["tag", "light"]);
    git(&lab.remote.seed, &["push", "-q", "origin", "--tags"]);

    let p = lab.export();
    assert_eq!((p.kind, p.seq, p.tags), (Kind::Full, 1, 2));
    assert!(p.new_series);
    assert!(
        p.warnings.iter().any(|w| w.contains("新的序号组")),
        "{:?}",
        p.warnings
    );
    assert_eq!(
        p.file,
        package::payload_name("demo", Kind::Full, 1, Some(&p.series))
    );

    let m = lab.manifest(&p.file);
    let gitlab = lab.gitlab_refs();
    assert_eq!(
        m.ref_map(),
        gitlab,
        "manifest lists exactly GitLab's branches and tags"
    );
    assert_eq!(
        m.repo_id,
        git(&lab.remote.seed, &["rev-list", "--max-parents=0", "main"])
    );
    let state = lab.state().unwrap();
    assert_eq!(
        (state.seq, state.kind, &state.series, &state.refs),
        (1, Kind::Full, &p.series, &gitlab)
    );

    // 全量包可以在空仓库中独立还原，含附注标签对象。
    let replay = apply_bundles(lab.root.path(), &lab.transfer, &[&p.file]);
    assert_eq!(repo::public_refs(&quiet(), &replay).unwrap(), gitlab);
    assert_eq!(git(&replay, &["cat-file", "-t", "refs/tags/v1"]), "tag");
}

#[test]
fn incremental_export_contains_only_new_objects() {
    let lab = Intranet::new();
    let full = lab.export();
    let old_main = git(&lab.mirror, &["rev-parse", "refs/heads/main"]);
    let new_main = lab.remote.push_commit("main", "a.txt", "two");
    let feature = lab.remote.push_commit("feature/a", "b.txt", "b");

    let incr = lab.export();
    assert_eq!(
        (incr.kind, incr.seq, &incr.series),
        (Kind::Incr, 2, &full.series)
    );
    assert!(!incr.new_series);
    assert!(incr.warnings.is_empty(), "{:?}", incr.warnings);

    // 增量包以上次导出的提交为前提，不包含旧对象：单独无法还原。
    let bundle = lab.transfer.join(&incr.file);
    assert_eq!(
        bundle_prerequisites(&lab.mirror, &bundle),
        std::slice::from_ref(&old_main)
    );
    let empty = lab.root.path().join("empty.git");
    git(
        lab.root.path(),
        &["init", "-q", "--bare", empty.to_str().unwrap()],
    );
    assert!(
        !git_raw(&empty, &["bundle", "verify", bundle.to_str().unwrap()])
            .status
            .success()
    );
    let objects = git(
        &lab.mirror,
        &["bundle", "list-heads", bundle.to_str().unwrap()],
    );
    assert!(objects.contains(&new_main) && objects.contains(&feature));

    // 依序应用全量 + 增量后与 GitLab 一致。
    let replay = apply_bundles(lab.root.path(), &lab.transfer, &[&full.file, &incr.file]);
    assert_eq!(
        repo::public_refs(&quiet(), &replay).unwrap(),
        lab.gitlab_refs()
    );
    assert_eq!(lab.manifest(&incr.file).ref_map(), lab.gitlab_refs());
}

#[test]
fn new_branch_on_existing_commit_falls_back_to_full() {
    let lab = Intranet::new();
    let full = lab.export();
    let head = git(&lab.remote.seed, &["rev-parse", "HEAD"]);
    git(
        &lab.remote.seed,
        &[
            "push",
            "-q",
            "origin",
            &format!("{head}:refs/heads/feature/a"),
        ],
    );

    let p = lab.export();
    assert_eq!((p.kind, p.seq, &p.series), (Kind::Full, 2, &full.series));
    assert!(
        p.warnings
            .iter()
            .any(|w| w.contains("引用发生变化但没有新对象")),
        "{:?}",
        p.warnings
    );
    assert_eq!(
        p.file,
        package::payload_name("demo", Kind::Full, 2, Some(&full.series))
    );
    assert!(lab
        .manifest(&p.file)
        .ref_map()
        .contains_key("refs/heads/feature/a"));
    assert_eq!(lab.state().unwrap().kind, Kind::Full);
}

#[test]
fn deleted_branch_is_dropped_from_next_package() {
    let lab = Intranet::new();
    lab.remote.push_commit("feature/a", "b.txt", "b");
    let full = lab.export();
    assert!(lab
        .manifest(&full.file)
        .ref_map()
        .contains_key("refs/heads/feature/a"));
    git(
        &lab.remote.seed,
        &["push", "-q", "origin", "--delete", "feature/a"],
    );

    let p = lab.export();
    assert_eq!(
        (p.kind, p.seq),
        (Kind::Full, 2),
        "ref-only change exports a full package"
    );
    assert!(p
        .warnings
        .iter()
        .any(|w| w.contains("引用发生变化但没有新对象")));
    let refs = lab.manifest(&p.file).ref_map();
    assert!(!refs.contains_key("refs/heads/feature/a"));
    assert_eq!(refs, lab.gitlab_refs());
    assert!(!lab
        .state()
        .unwrap()
        .refs
        .contains_key("refs/heads/feature/a"));
}

#[test]
fn unchanged_mirror_exports_nothing() {
    let lab = Intranet::new();
    lab.export();
    let state = lab.state().unwrap();
    let files = lab.files();
    assert!(matches!(
        lab.try_export().unwrap(),
        ExportOutcome::NothingToSync
    ));
    assert!(matches!(
        lab.try_export().unwrap(),
        ExportOutcome::NothingToSync
    ));
    assert_eq!(lab.files(), files);
    assert_eq!(lab.state().unwrap(), state);
}

#[test]
fn mirror_of_another_project_with_old_state_is_rejected() {
    let lab = Intranet::new();
    lab.export();
    let state_file = std::fs::read(export::state_path(&lab.mirror)).unwrap();

    // 另一个项目的 GitLab，用户把镜像目录换成它的镜像但沿用了旧记录。
    let other_root = lab.root.path().join("other");
    std::fs::create_dir_all(&other_root).unwrap();
    let other = Remote::new(&other_root);
    // 同一秒内由相同内容生成的根提交会相同；用独立的孤立历史保证根提交不同。
    git(&other.seed, &["checkout", "-q", "--orphan", "unrelated"]);
    commit(&other.seed, "z.txt", "unrelated");
    git(&other.seed, &["push", "-q", "-f", "origin", "HEAD:main"]);
    let replaced = lab.root.path().join("replaced");
    export::create_mirror(&quiet(), &other.url(), &replaced).unwrap();
    std::fs::create_dir_all(replaced.join("offline-sync")).unwrap();
    std::fs::write(export::state_path(&replaced), &state_file).unwrap();
    let files = lab.files();

    let spec = ExportSpec {
        mirror: &replaced,
        ..lab.spec()
    };
    let err = export::export(&quiet(), &spec).unwrap_err();
    assert!(
        matches!(&err, SyncError::Conflict(m) if m.contains("不是同一个项目")),
        "{err:?}"
    );
    assert_eq!(lab.files(), files);
    assert_eq!(
        std::fs::read(export::state_path(&replaced)).unwrap(),
        state_file
    );
}

#[test]
fn lost_state_starts_new_series_from_one() {
    let lab = Intranet::new();
    let first = lab.export();
    lab.remote.push_commit("main", "a.txt", "two");
    lab.export();
    std::fs::remove_file(export::state_path(&lab.mirror)).unwrap();
    let bak =
        std::path::PathBuf::from(format!("{}.bak", export::state_path(&lab.mirror).display()));
    let _ = std::fs::remove_file(bak);

    let p = lab.export();
    assert_eq!((p.kind, p.seq), (Kind::Full, 1));
    assert!(p.new_series);
    assert_ne!(p.series, first.series, "must not resume the old series");
    assert!(p.warnings.iter().any(|w| w.contains("新的序号组")));
    assert_ne!(p.file, first.file, "old #1 is not overwritten");
    assert_eq!(
        lab.files()
            .iter()
            .filter(|f| f.ends_with(".bundle"))
            .count(),
        3
    );
    let state = lab.state().unwrap();
    assert_eq!((state.seq, state.series), (1, p.series));
}

#[test]
fn tags_are_exported_incrementally() {
    let lab = Intranet::new();
    lab.export();
    // 新附注标签指向已有提交：只有新标签对象。
    git(&lab.remote.seed, &["tag", "-a", "v1", "-m", "one"]);
    git(&lab.remote.seed, &["push", "-q", "origin", "v1"]);
    let p = lab.export();
    assert_eq!((p.kind, p.seq, p.tags), (Kind::Incr, 2, 1));
    let tag = git(&lab.remote.bare, &["rev-parse", "refs/tags/v1"]);
    assert_eq!(
        lab.manifest(&p.file).ref_map().get("refs/tags/v1"),
        Some(&tag)
    );

    // 删除标签：引用变化无新对象 → 全量。
    git(
        &lab.remote.seed,
        &["push", "-q", "origin", "--delete", "v1"],
    );
    let p = lab.export();
    assert_eq!((p.kind, p.seq, p.tags), (Kind::Full, 3, 0));
    assert!(!lab.manifest(&p.file).ref_map().contains_key("refs/tags/v1"));
}

#[test]
fn missing_mainline_is_rejected() {
    let lab = Intranet::new();
    let spec = ExportSpec {
        mainline: "develop",
        ..lab.spec()
    };
    let err = export::export(&quiet(), &spec).unwrap_err();
    assert!(
        matches!(&err, SyncError::Invalid(m) if m.contains("主线分支")),
        "{err:?}"
    );
    assert!(lab.files().is_empty());
    assert!(lab.state().is_none());
}
