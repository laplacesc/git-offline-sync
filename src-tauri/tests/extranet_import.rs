//! 外网导入（extranet-import）：外网镜像的建立、按序导入、确认、队列，以及开发仓库同步。
//! 包全部由内网导出 API 真实生成。

#[path = "support/lab.rs"]
mod lab;
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use git_offline_sync_lib::core::error::SyncError;
use git_offline_sync_lib::core::extranet::dev_repo::{self, PUSH_DISABLED};
use git_offline_sync_lib::core::extranet::mirror_import::{self, ConfirmReason, Verdict};
use git_offline_sync_lib::core::extranet::return_export;
use git_offline_sync_lib::core::package::{self, Kind, Manifest, RefEntry};

use lab::{Lab, Pkg, IDENTITY, PROJECT};
use support::{commit, git, git_raw};

fn invalid_with<T: std::fmt::Debug>(r: Result<T, SyncError>, needle: &str) {
    match r {
        Err(SyncError::Invalid(m)) => assert!(m.contains(needle), "message {m:?} lacks {needle:?}"),
        other => panic!("expected Invalid containing {needle:?}, got {other:?}"),
    }
}

/// 目录下所有文件的路径与内容（用于断言“未修改”）。
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.insert(p.clone(), Vec::new());
                stack.push(p);
            } else {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn manifest_path(lab: &Lab, file: &str) -> PathBuf {
    lab.ex_transfer.join(package::manifest_name(file))
}

fn write_manifest(lab: &Lab, file: &str, m: &Manifest) {
    std::fs::write(
        manifest_path(lab, file),
        serde_json::to_vec_pretty(m).unwrap(),
    )
    .unwrap();
}

fn verdict_of(items: &[mirror_import::QueueItem], file: &str) -> Verdict {
    items
        .iter()
        .find(|i| i.package.file == file)
        .unwrap_or_else(|| panic!("{file} not in queue"))
        .verdict
        .clone()
}

// ---------- 外网镜像 ----------

#[test]
fn first_import_must_be_full() {
    let lab = Lab::new();
    let full = lab.export_only(false);
    lab.bump("two");
    let incr = lab.export(false);
    assert_eq!((full.kind, incr.kind), (Kind::Full, Kind::Incr));

    let queue = mirror_import::queue(&lab.g, &lab.ex_mirror, &lab.ex_transfer, PROJECT).unwrap();
    assert!(matches!(
        verdict_of(&queue, &incr.file),
        Verdict::Rejected { .. }
    ));

    invalid_with(lab.import(&incr.file, None), "首次导入必须使用全量包");
    assert!(
        !lab.ex_mirror.exists(),
        "rejected first import must not create the mirror"
    );

    // 空目录同样要求全量包，且不被改动。
    std::fs::create_dir_all(&lab.ex_mirror).unwrap();
    invalid_with(lab.import(&incr.file, None), "首次导入必须使用全量包");
    assert!(snapshot(&lab.ex_mirror).is_empty());
}

#[test]
fn full_import_creates_marked_read_only_mirror() {
    let lab = Lab::new();
    support::git(&lab.remote.seed, &["tag", "v1"]);
    support::git(&lab.remote.seed, &["push", "-q", "origin", "v1"]);
    lab.remote.push_commit("feature/a", "f.txt", "feature");
    let full = lab.export(false);

    // 目标目录为空目录也可以。
    std::fs::create_dir_all(&lab.ex_mirror).unwrap();
    let out = lab.import(&full.file, None).unwrap();
    assert_eq!(
        (out.seq, out.kind, out.series.as_str()),
        (1, Kind::Full, full.series.as_str())
    );
    assert_eq!(out.added, 3);

    assert_eq!(
        git(&lab.ex_mirror, &["rev-parse", "--is-bare-repository"]),
        "true"
    );
    assert_eq!(
        git(&lab.ex_mirror, &["config", "offlineSync.role"]),
        "ext-mirror-v3"
    );
    assert_eq!(lab.mirror_refs(), lab.intranet_refs());
    let state = lab.state().unwrap();
    assert_eq!(
        (state.seq, state.kind, state.series.as_str()),
        (1, Kind::Full, full.series.as_str())
    );
    assert_eq!(state.payload, full.file);
    assert_eq!(state.back_seq, 0);
    assert_eq!(
        state.repo_id,
        git(&lab.remote.seed, &["rev-list", "--max-parents=0", "main"])
    );
    let info = mirror_import::mirror_info(&lab.g, &lab.ex_mirror).unwrap();
    assert!(info.ready);
    assert_eq!((info.branches, info.tags, info.seq), (2, 1, Some(1)));

    // 任何推送都被拒绝，引用不变。
    let before = lab.mirror_refs();
    let mirror = lab.ex_mirror.to_str().unwrap();
    let push = git_raw(
        &lab.remote.seed,
        &["push", mirror, "main:refs/heads/pushed"],
    );
    assert!(!push.status.success());
    assert!(String::from_utf8_lossy(&push.stderr).contains("offline-sync"));
    let push = git_raw(
        &lab.remote.seed,
        &["push", "--force", mirror, "feature/a:main"],
    );
    assert!(!push.status.success());
    assert_eq!(lab.mirror_refs(), before);
}

#[test]
fn foreign_directories_are_rejected_untouched() {
    let lab = Lab::new();
    let full = lab.export(false);

    // 普通文件夹。
    std::fs::create_dir_all(&lab.ex_mirror).unwrap();
    std::fs::write(lab.ex_mirror.join("notes.txt"), "keep me").unwrap();
    let before = snapshot(&lab.ex_mirror);
    assert!(matches!(
        lab.import(&full.file, None),
        Err(SyncError::Conflict(_))
    ));
    assert_eq!(snapshot(&lab.ex_mirror), before);

    // 普通（非裸）仓库。
    let work = lab.path("work-repo");
    git(
        lab.root.path(),
        &["clone", "-q", &lab.remote.url(), work.to_str().unwrap()],
    );
    let before = snapshot(&work);
    let r = mirror_import::import(&lab.g, &work, &lab.payload(&full.file), PROJECT, None);
    assert!(matches!(r, Err(SyncError::Conflict(_))), "{r:?}");
    assert_eq!(snapshot(&work), before);

    // 未标记的裸仓库（例如内网镜像本身）。
    let before = snapshot(&lab.in_mirror);
    let r = mirror_import::import(
        &lab.g,
        &lab.in_mirror,
        &lab.payload(&full.file),
        PROJECT,
        None,
    );
    assert!(matches!(r, Err(SyncError::Conflict(_))), "{r:?}");
    assert_eq!(snapshot(&lab.in_mirror), before);
}

// ---------- 按序导入 ----------

#[test]
fn next_incremental_is_imported() {
    let lab = Lab::ready();
    let tip = lab.bump("two");
    let incr = lab.export(false);
    assert_eq!((incr.kind, incr.seq), (Kind::Incr, 2));

    let p = lab.preview(&incr.file);
    assert_eq!(p.verdict, Verdict::Next);
    assert!(p.confirmation.is_none());
    let main = p
        .changes
        .iter()
        .find(|c| c.name == "refs/heads/main")
        .unwrap();
    assert_eq!(main.new.as_deref(), Some(tip.as_str()));
    assert!(main.old.is_some());

    let out = lab.import(&incr.file, None).unwrap();
    assert_eq!(
        (out.seq, out.kind, out.updated, out.added, out.deleted),
        (2, Kind::Incr, 1, 0, 0)
    );
    assert_eq!(lab.mirror_refs(), lab.intranet_refs());
    let state = lab.state().unwrap();
    assert_eq!(
        (state.seq, state.kind, state.payload.as_str()),
        (2, Kind::Incr, incr.file.as_str())
    );
}

#[test]
fn already_imported_packages_are_marked_and_not_reimported() {
    let lab = Lab::ready();
    lab.bump("two");
    let incr = lab.export(false);
    lab.import(&incr.file, None).unwrap();
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    let queue = mirror_import::queue(&lab.g, &lab.ex_mirror, &lab.ex_transfer, PROJECT).unwrap();
    assert_eq!(verdict_of(&queue, &incr.file), Verdict::Imported);
    invalid_with(lab.import(&incr.file, None), "已导入");
    assert_eq!(lab.state().unwrap(), state, "state must not be rewritten");
    assert_eq!(lab.mirror_refs(), refs);
}

#[test]
fn reimport_after_state_write_failure_gives_same_result() {
    let lab = Lab::ready();
    let before = lab.state().unwrap();
    lab.bump("two");
    let incr = lab.export(false);
    lab.import(&incr.file, None).unwrap();
    let refs = lab.mirror_refs();
    // 模拟：引用已替换，但同步记录未写入。
    mirror_import::save_state(&lab.ex_mirror, &before).unwrap();

    let out = lab.import(&incr.file, None).unwrap();
    assert_eq!(out.seq, 2);
    assert_eq!((out.added, out.updated, out.deleted), (0, 0, 0));
    assert_eq!(lab.mirror_refs(), refs);
    assert_eq!(lab.state().unwrap().seq, 2);
}

#[test]
fn gap_is_rejected_listing_missing_seqs() {
    let lab = Lab::ready();
    lab.bump("two");
    let p2 = lab.export_only(false);
    lab.bump("three");
    let p3 = lab.export_only(false);
    lab.bump("four");
    let p4 = lab.export(false);
    assert_eq!((p2.seq, p3.seq, p4.seq), (2, 3, 4));
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    assert_eq!(
        lab.preview(&p4.file).verdict,
        Verdict::Gap {
            missing: vec![2, 3]
        }
    );
    match lab.import(&p4.file, None) {
        Err(SyncError::Invalid(m)) => assert!(m.contains("#2") && m.contains("#3"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(lab.state().unwrap(), state);
    assert_eq!(lab.mirror_refs(), refs);

    // 补齐后按序导入。
    lab.carry(&p2.file);
    lab.carry(&p3.file);
    for p in [&p2, &p3, &p4] {
        assert_eq!(lab.import(&p.file, None).unwrap().seq, p.seq);
    }
    assert_eq!(lab.mirror_refs(), lab.intranet_refs());
}

// ---------- 需要确认的全量包 ----------

#[test]
fn full_jump_requires_confirmation() {
    let lab = Lab::ready();
    lab.bump("two");
    lab.export_only(false);
    let tip = lab.bump("three");
    let full = lab.export(true);
    assert_eq!((full.kind, full.seq), (Kind::Full, 3));
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    let p = lab.preview(&full.file);
    assert_eq!(
        p.verdict,
        Verdict::NeedsConfirm {
            reason: ConfirmReason::FullJump
        }
    );
    let main = p
        .changes
        .iter()
        .find(|c| c.name == "refs/heads/main")
        .unwrap();
    assert_eq!(main.new.as_deref(), Some(tip.as_str()));
    let confirmation = p.confirmation.expect("confirmation for a jump");

    invalid_with(lab.import(&full.file, None), "确认");
    assert_eq!(lab.state().unwrap(), state);
    assert_eq!(lab.mirror_refs(), refs);

    let out = lab.import(&full.file, Some(&confirmation)).unwrap();
    assert_eq!((out.seq, out.kind), (3, Kind::Full));
    assert_eq!(lab.state().unwrap().seq, 3);
    assert_eq!(lab.mirror_refs(), lab.intranet_refs());
}

#[test]
fn full_rollback_requires_confirmation() {
    let lab = Lab::new();
    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    let old_refs = lab.mirror_refs();
    for text in ["two", "three"] {
        lab.bump(text);
        let p = lab.export(false);
        lab.import(&p.file, None).unwrap();
    }
    assert_eq!(lab.state().unwrap().seq, 3);
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    let queue = mirror_import::queue(&lab.g, &lab.ex_mirror, &lab.ex_transfer, PROJECT).unwrap();
    let rollback = Verdict::NeedsConfirm {
        reason: ConfirmReason::FullRollback,
    };
    assert_eq!(verdict_of(&queue, &full.file), rollback);
    let p = lab.preview(&full.file);
    assert_eq!(p.verdict, rollback);
    invalid_with(lab.import(&full.file, None), "确认");
    assert_eq!(lab.state().unwrap(), state);
    assert_eq!(lab.mirror_refs(), refs);

    lab.import(&full.file, p.confirmation.as_ref()).unwrap();
    assert_eq!(lab.state().unwrap().seq, 1);
    assert_eq!(lab.mirror_refs(), old_refs);
}

#[test]
fn new_series_requires_confirmation_and_other_series_incr_is_rejected() {
    let lab = Lab::ready();
    let a = lab.state().unwrap().series;
    // 内网重装：新镜像、新序号组。
    let tip = lab.bump("reinstalled");
    let mirror_b = lab.intranet_mirror("in-mirror-b");
    let b1 = lab.export_from(&mirror_b, PROJECT, false);
    lab.carry(&b1.file);
    assert_ne!(b1.series, a);
    assert_eq!((b1.kind, b1.seq), (Kind::Full, 1));
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    let p = lab.preview(&b1.file);
    assert_eq!(
        p.verdict,
        Verdict::NeedsConfirm {
            reason: ConfirmReason::NewSeries
        }
    );
    assert!(p
        .changes
        .iter()
        .any(|c| c.new.as_deref() == Some(tip.as_str())));
    invalid_with(lab.import(&b1.file, None), "确认");
    assert_eq!(lab.state().unwrap(), state);
    assert_eq!(lab.mirror_refs(), refs);

    lab.import(&b1.file, p.confirmation.as_ref()).unwrap();
    let state = lab.state().unwrap();
    assert_eq!((state.series.as_str(), state.seq), (b1.series.as_str(), 1));

    // 旧序号组的增量包永远被拒绝（即使带着确认对象）。
    lab.bump("old series");
    let a2 = lab.export(false);
    assert_eq!((a2.kind, a2.series.as_str()), (Kind::Incr, a.as_str()));
    let refs = lab.mirror_refs();
    let p = lab.preview(&a2.file);
    assert!(
        matches!(p.verdict, Verdict::Rejected { .. }),
        "{:?}",
        p.verdict
    );
    assert!(p.confirmation.is_none());
    invalid_with(lab.import(&a2.file, None), "另一个序号组");
    assert_eq!(lab.mirror_refs(), refs);
    assert_eq!(lab.state().unwrap(), state);
}

#[test]
fn stale_confirmation_is_rejected() {
    let lab = Lab::ready();
    lab.bump("two");
    let p2 = lab.export(false);
    lab.bump("three");
    lab.export_only(false);
    lab.bump("four");
    let full = lab.export(true);
    assert_eq!(full.seq, 4);

    let seen = lab
        .preview(&full.file)
        .confirmation
        .expect("jump needs confirmation");
    // 确认之后，另一个包更新了镜像。
    lab.import(&p2.file, None).unwrap();
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();
    let r = lab.import(&full.file, Some(&seen));
    assert!(matches!(r, Err(SyncError::Stale(_))), "{r:?}");
    assert_eq!(lab.state().unwrap(), state);
    assert_eq!(lab.mirror_refs(), refs);

    // 镜像引用被改动（序号未变）同样过期。
    let fresh = lab.preview(&full.file).confirmation.unwrap();
    git(&lab.ex_mirror, &["update-ref", "refs/tags/touched", "HEAD"]);
    let r = lab.import(&full.file, Some(&fresh));
    assert!(matches!(r, Err(SyncError::Stale(_))), "{r:?}");
    git(&lab.ex_mirror, &["update-ref", "-d", "refs/tags/touched"]);

    // 重新确认后成功。
    let fresh = lab.preview(&full.file).confirmation.unwrap();
    assert_eq!(lab.import(&full.file, Some(&fresh)).unwrap().seq, 4);
    assert_eq!(lab.mirror_refs(), lab.intranet_refs());
}

// ---------- 引用快照 ----------

#[test]
fn snapshot_deletes_branches_and_tags_and_head_follows_mainline() {
    let lab = Lab::with_mainline("develop");
    lab.remote.push_commit("feature/a", "a2.txt", "a");
    git(&lab.remote.seed, &["tag", "t-old"]);
    git(&lab.remote.seed, &["push", "-q", "origin", "t-old"]);
    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    assert!(lab.mirror_refs().contains_key("refs/heads/feature/a"));
    assert_eq!(
        git(&lab.ex_mirror, &["symbolic-ref", "HEAD"]),
        "refs/heads/develop"
    );

    git(
        &lab.remote.seed,
        &["push", "-q", "origin", "--delete", "feature/a", "t-old"],
    );
    lab.bump("develop two");
    let incr = lab.export(false);
    let out = lab.import(&incr.file, None).unwrap();
    assert_eq!(out.deleted, 2);
    let refs = lab.mirror_refs();
    assert!(!refs.contains_key("refs/heads/feature/a"));
    assert!(!refs.contains_key("refs/tags/t-old"));
    assert_eq!(refs, lab.intranet_refs());
    assert_eq!(
        git(&lab.ex_mirror, &["symbolic-ref", "HEAD"]),
        "refs/heads/develop"
    );

    // 开发仓库克隆后检出主线。
    lab.sync_dev().unwrap();
    assert_eq!(
        git(&lab.dev, &["symbolic-ref", "--short", "HEAD"]),
        "develop"
    );
}

// ---------- 损坏或不完整的包 ----------

#[test]
fn package_missing_base_objects_changes_nothing() {
    let lab = Lab::ready();
    let c2 = lab.bump("two");
    lab.bump("three");
    let incr = lab.export(false);
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    // 用依赖 C2 的瘦 bundle 替换载荷（外网镜像只有 C1），清单摘要同步更新。
    let payload = lab.payload(&incr.file);
    std::fs::remove_file(&payload).unwrap();
    git(
        &lab.in_mirror,
        &[
            "bundle",
            "create",
            "-q",
            payload.to_str().unwrap(),
            "refs/heads/main",
            &format!("^{c2}"),
        ],
    );
    let mut m = Manifest::read(&manifest_path(&lab, &incr.file)).unwrap();
    (m.payload.size, m.payload.sha256) = package::digest_file(&payload).unwrap();
    m.refs.retain(|r| r.name == "refs/heads/main");
    write_manifest(&lab, &incr.file, &m);
    assert_eq!(lab.preview(&incr.file).verdict, Verdict::Next);

    let err = lab.import(&incr.file, None).unwrap_err();
    assert!(err.to_string().contains(&c2), "{err}");
    assert_eq!(lab.mirror_refs(), refs);
    assert_eq!(lab.state().unwrap(), state);
}

#[test]
fn manifest_refs_not_backed_by_payload_change_nothing() {
    let lab = Lab::ready();
    let first = lab.mirror_refs()["refs/heads/main"].clone();
    lab.bump("two");
    let incr = lab.export(false);
    let original = Manifest::read(&manifest_path(&lab, &incr.file)).unwrap();
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    // 清单列出 bundle 中没有的对象。
    let mut ghost = original.clone();
    ghost.refs.push(RefEntry {
        name: "refs/heads/ghost".into(),
        oid: "1234567890abcdef1234567890abcdef12345678".into(),
        base: None,
    });
    // 清单与 bundle 对同一引用给出不同对象。
    let mut moved = original.clone();
    for r in &mut moved.refs {
        if r.name == "refs/heads/main" {
            r.oid = first.clone();
        }
    }
    for (m, needle) in [(ghost, "ghost"), (moved, "refs/heads/main")] {
        write_manifest(&lab, &incr.file, &m);
        invalid_with(lab.import(&incr.file, None), needle);
        assert_eq!(lab.mirror_refs(), refs);
        assert_eq!(lab.state().unwrap(), state);
    }

    write_manifest(&lab, &incr.file, &original);
    assert_eq!(lab.import(&incr.file, None).unwrap().seq, 2);
}

#[test]
fn corrupted_payload_changes_nothing() {
    let lab = Lab::ready();
    lab.bump("two");
    let incr = lab.export(false);
    let state = lab.state().unwrap();
    let refs = lab.mirror_refs();

    let payload = lab.payload(&incr.file);
    let good = std::fs::read(&payload).unwrap();
    std::fs::write(&payload, &good[..good.len() / 2]).unwrap();
    invalid_with(lab.import(&incr.file, None), "已损坏");
    let mut flipped = good.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 0xff;
    std::fs::write(&payload, &flipped).unwrap();
    invalid_with(lab.import(&incr.file, None), "已损坏");
    assert_eq!(lab.mirror_refs(), refs);
    assert_eq!(lab.state().unwrap(), state);

    std::fs::write(&payload, &good).unwrap();
    assert_eq!(lab.import(&incr.file, None).unwrap().seq, 2);
}

// ---------- 待导入列表 ----------

#[test]
fn queue_classifies_packages() {
    let lab = Lab::ready();
    let full1 = lab.state().unwrap().payload;
    lab.bump("two");
    let p2 = lab.export(false);
    lab.bump("three");
    let p3 = lab.export(false);
    lab.bump("four");
    let full4 = lab.export(true);

    // 新序号组的全量包与它的增量包。
    let mirror_b = lab.intranet_mirror("in-mirror-b");
    let b1 = lab.export_from(&mirror_b, PROJECT, false);
    lab.carry(&b1.file);
    lab.bump("b two");
    let b2 = lab.export_from(&mirror_b, PROJECT, false);
    lab.carry(&b2.file);
    // 其他项目的包。
    let mirror_c = lab.intranet_mirror("in-mirror-c");
    let other = lab.export_from(&mirror_c, "other", false);
    lab.carry(&other.file);
    // 没有清单的包。
    std::fs::write(
        lab.ex_transfer.join("demo-full-0009-deadbeef.bundle"),
        "junk",
    )
    .unwrap();
    // 回传包不在列表中。
    git(&lab.dev, &["checkout", "-qb", "feature/back"]);
    commit(&lab.dev, "back.txt", "back");
    let back = return_export::export(
        &lab.g,
        &return_export::ReturnSpec {
            project: PROJECT,
            mirror: &lab.ex_mirror,
            dev: &lab.dev,
            transfer: &lab.ex_transfer,
            branches: &["feature/back".into()],
        },
    )
    .unwrap();

    let queue = mirror_import::queue(&lab.g, &lab.ex_mirror, &lab.ex_transfer, PROJECT).unwrap();
    assert!(queue.iter().all(|i| i.package.file != back.file));
    let v = |p: &Pkg| verdict_of(&queue, &p.file);
    assert_eq!(verdict_of(&queue, &full1), Verdict::Imported);
    assert_eq!(v(&p2), Verdict::Next);
    assert_eq!(v(&p3), Verdict::Gap { missing: vec![2] });
    assert_eq!(
        v(&full4),
        Verdict::NeedsConfirm {
            reason: ConfirmReason::FullJump
        }
    );
    assert_eq!(
        v(&b1),
        Verdict::NeedsConfirm {
            reason: ConfirmReason::NewSeries
        }
    );
    assert!(matches!(v(&b2), Verdict::Rejected { reason } if reason.contains("序号组")));
    assert!(matches!(v(&other), Verdict::Rejected { reason } if reason.contains("other")));
    let junk = queue
        .iter()
        .find(|i| i.package.file == "demo-full-0009-deadbeef.bundle")
        .unwrap();
    assert!(junk.package.manifest.is_none());
    assert_eq!(junk.package.problem.as_deref(), Some("缺少清单"));
    assert!(matches!(&junk.verdict, Verdict::Rejected { reason } if reason == "缺少清单"));
    assert_eq!(queue.len(), 8);
}

// ---------- 开发仓库 ----------

#[test]
fn dev_sync_clones_with_identity_and_push_disabled() {
    let lab = Lab::new();
    // 镜像尚未导入时拒绝。
    invalid_with(lab.sync_dev(), "外网镜像");
    assert!(!lab.dev.exists());

    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    let empty = lab.path("dev-empty");
    std::fs::create_dir_all(&empty).unwrap();
    for dev in [&lab.dev, &empty] {
        dev_repo::sync(&lab.g, dev, &lab.ex_mirror, &IDENTITY).unwrap();
        assert_eq!(git(dev, &["config", "user.name"]), IDENTITY.name);
        assert_eq!(git(dev, &["config", "user.email"]), IDENTITY.email);
        assert_eq!(
            git(dev, &["config", "remote.origin.pushurl"]),
            PUSH_DISABLED
        );
        assert_eq!(git(dev, &["symbolic-ref", "--short", "HEAD"]), "main");
        assert_eq!(
            git(dev, &["rev-parse", "HEAD"]),
            lab.mirror_refs()["refs/heads/main"]
        );
        commit(dev, "x.txt", "local");
        assert!(!git_raw(dev, &["push", "origin", "HEAD:refs/heads/pushed"])
            .status
            .success());
        assert!(!lab.mirror_refs().contains_key("refs/heads/pushed"));
        assert!(dev_repo::status(&lab.g, dev, &lab.ex_mirror).ready);
    }
}

#[test]
fn dev_sync_only_touches_remote_tracking_refs_and_tags() {
    let lab = Lab::new();
    lab.remote.push_commit("feature/old", "old.txt", "old");
    git(&lab.remote.seed, &["tag", "t-old"]);
    git(&lab.remote.seed, &["push", "-q", "origin", "t-old"]);
    let full = lab.export(false);
    lab.import(&full.file, None).unwrap();
    lab.sync_dev().unwrap();
    let dev = &lab.dev;
    assert!(!git(
        dev,
        &[
            "for-each-ref",
            "refs/remotes/origin/feature/old",
            "refs/tags/t-old"
        ]
    )
    .is_empty());

    // 本地分支、已暂存、未暂存、未跟踪修改，以及一个附加 worktree 里的修改。
    git(dev, &["branch", "mine"]);
    let local_tip = commit(dev, "local.txt", "local work");
    std::fs::write(dev.join("a.txt"), "edited").unwrap();
    std::fs::write(dev.join("staged.txt"), "staged").unwrap();
    git(dev, &["add", "staged.txt"]);
    std::fs::write(dev.join("untracked.txt"), "untracked").unwrap();
    let side = lab.path("side");
    git(
        dev,
        &["worktree", "add", "-q", side.to_str().unwrap(), "mine"],
    );
    std::fs::write(side.join("a.txt"), "side edit").unwrap();
    // 推送地址被手动改回。
    git(
        dev,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            lab.ex_mirror.to_str().unwrap(),
        ],
    );

    let heads = git(dev, &["for-each-ref", "refs/heads"]);
    let status = git(dev, &["status", "--porcelain"]);
    let side_status = git(&side, &["status", "--porcelain"]);
    let files = ["a.txt", "staged.txt", "untracked.txt", "local.txt"]
        .map(|f| std::fs::read(dev.join(f)).unwrap());

    git(
        &lab.remote.seed,
        &["push", "-q", "origin", "--delete", "feature/old", "t-old"],
    );
    let tip = lab.bump("two");
    lab.remote.push_commit("feature/new", "new.txt", "new");
    git(&lab.remote.seed, &["tag", "v1"]);
    git(&lab.remote.seed, &["push", "-q", "origin", "v1"]);
    let incr = lab.export(false);
    lab.import(&incr.file, None).unwrap();
    assert_eq!(
        dev_repo::status(&lab.g, dev, &lab.ex_mirror).behind_mirror,
        3
    );
    lab.sync_dev().unwrap();

    assert_eq!(git(dev, &["rev-parse", "refs/remotes/origin/main"]), tip);
    assert!(!git(
        dev,
        &[
            "for-each-ref",
            "refs/remotes/origin/feature/new",
            "refs/tags/v1"
        ]
    )
    .is_empty());
    assert!(git(
        dev,
        &[
            "for-each-ref",
            "refs/remotes/origin/feature/old",
            "refs/tags/t-old"
        ]
    )
    .is_empty());
    assert_eq!(git(dev, &["for-each-ref", "refs/heads"]), heads);
    assert_eq!(git(dev, &["rev-parse", "HEAD"]), local_tip);
    assert_eq!(git(dev, &["status", "--porcelain"]), status);
    assert_eq!(git(&side, &["status", "--porcelain"]), side_status);
    assert_eq!(
        ["a.txt", "staged.txt", "untracked.txt", "local.txt"]
            .map(|f| std::fs::read(dev.join(f)).unwrap()),
        files
    );
    assert_eq!(
        git(dev, &["config", "remote.origin.pushurl"]),
        PUSH_DISABLED
    );
    assert_eq!(
        dev_repo::status(&lab.g, dev, &lab.ex_mirror).behind_mirror,
        0
    );
}

#[test]
fn dev_sync_refuses_repo_pointing_elsewhere() {
    let lab = Lab::ready();
    // origin 指向 GitLab 而非外网镜像：其远程分支与标签不能被裁剪。
    let other = lab.path("other");
    git(
        lab.root.path(),
        &["clone", "-q", &lab.remote.url(), other.to_str().unwrap()],
    );
    git(&other, &["tag", "keep-me"]);
    let refs = git(&other, &["for-each-ref"]);
    let r = dev_repo::sync(&lab.g, &other, &lab.ex_mirror, &IDENTITY);
    assert!(matches!(r, Err(SyncError::Conflict(_))), "{r:?}");
    assert_eq!(git(&other, &["for-each-ref"]), refs);
    assert!(!dev_repo::status(&lab.g, &other, &lab.ex_mirror).ready);

    // origin 有两个地址。
    git(
        &lab.dev,
        &["remote", "set-url", "--add", "origin", &lab.remote.url()],
    );
    let r = lab.sync_dev();
    assert!(matches!(r, Err(SyncError::Conflict(_))), "{r:?}");
}

#[test]
fn dev_sync_refuses_bare_or_non_repo_directories() {
    let lab = Lab::ready();
    let bare = lab.path("bare.git");
    git(
        lab.root.path(),
        &[
            "clone",
            "-q",
            "--bare",
            lab.ex_mirror.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    let before = snapshot(&bare);
    invalid_with(
        dev_repo::sync(&lab.g, &bare, &lab.ex_mirror, &IDENTITY),
        "根目录",
    );
    assert_eq!(snapshot(&bare), before);

    let plain = lab.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::write(plain.join("f.txt"), "x").unwrap();
    invalid_with(
        dev_repo::sync(&lab.g, &plain, &lab.ex_mirror, &IDENTITY),
        "不是 Git 仓库",
    );

    // 开发仓库的子目录不是根目录。
    let sub = lab.dev.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("f.txt"), "x").unwrap();
    invalid_with(
        dev_repo::sync(&lab.g, &sub, &lab.ex_mirror, &IDENTITY),
        "根目录",
    );
}
