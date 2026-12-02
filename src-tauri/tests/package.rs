//! 同步包（sync-package）：清单校验、列表、冻结副本、原子发布与中断恢复。
//! 包由真实的内网导出生成，再在其上构造损坏或冲突的情形。

mod support;

use std::path::{Path, PathBuf};

use git_offline_sync_lib::core::error::SyncError;
use git_offline_sync_lib::core::intranet::export::{
    self, ExportOutcome, ExportSpec, IntranetState,
};
use git_offline_sync_lib::core::package::{self, Kind, Manifest, RefEntry};

use support::{quiet, Remote};

/// GitLab + 内网镜像 + 一个已导出的全量包。
struct Fixture {
    root: tempfile::TempDir,
    remote: Remote,
    mirror: PathBuf,
    transfer: PathBuf,
    file: String,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let remote = Remote::new(root.path());
        let mirror = root.path().join("mirror");
        let transfer = root.path().join("transfer");
        export::create_mirror(&quiet(), &remote.url(), &mirror).unwrap();
        let mut f = Fixture {
            root,
            remote,
            mirror,
            transfer,
            file: String::new(),
        };
        f.file = f.export().expect("first export");
        f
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

    fn export(&self) -> Result<String, SyncError> {
        match export::export(&quiet(), &self.spec())? {
            ExportOutcome::Exported { file, .. } => Ok(file),
            ExportOutcome::NothingToSync => panic!("expected a package"),
        }
    }

    fn payload(&self) -> PathBuf {
        self.transfer.join(&self.file)
    }

    fn manifest_path(&self) -> PathBuf {
        self.transfer.join(package::manifest_name(&self.file))
    }

    fn manifest(&self) -> Manifest {
        Manifest::read(&self.manifest_path()).unwrap()
    }

    fn write_manifest_json(&self, value: &serde_json::Value) {
        std::fs::write(
            self.manifest_path(),
            serde_json::to_vec_pretty(value).unwrap(),
        )
        .unwrap();
    }

    fn state(&self) -> Option<IntranetState> {
        export::load_state(&self.mirror).unwrap()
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
}

fn invalid_with<T: std::fmt::Debug>(r: Result<T, SyncError>, needle: &str) {
    match r {
        Err(SyncError::Invalid(m)) => assert!(m.contains(needle), "message {m:?} lacks {needle:?}"),
        other => panic!("expected Invalid containing {needle:?}, got {other:?}"),
    }
}

#[test]
fn exported_package_lists_with_full_manifest() {
    let f = Fixture::new();
    let listed = package::list(&f.transfer).unwrap();
    assert_eq!(listed.len(), 1);
    let entry = &listed[0];
    assert_eq!(entry.file, f.file);
    assert!(entry.problem.is_none());
    let m = entry.manifest.as_ref().unwrap();
    assert_eq!((m.format, m.kind, m.seq), (3, Kind::Full, 1));
    assert_eq!(m.project, "demo");
    assert_eq!(m.payload.file, f.file);
    let (size, sha) = package::digest_file(&f.payload()).unwrap();
    assert_eq!(
        (m.payload.size, m.payload.sha256.as_str()),
        (size, sha.as_str())
    );
    assert!(m.refs.iter().any(|r| r.name == "refs/heads/main"));
    let series = m.series.as_deref().unwrap();
    assert!(
        f.file.contains(&series.replace('-', "")[..8]),
        "{} vs {series}",
        f.file
    );
}

#[test]
fn old_or_missing_format_is_incompatible_and_payload_untouched() {
    let f = Fixture::new();
    let original = serde_json::to_value(f.manifest()).unwrap();
    let frozen_before = std::fs::read(f.payload()).unwrap();

    for format in [Some(2), Some(1), None] {
        let mut v = original.clone();
        match format {
            Some(n) => v["format"] = n.into(),
            None => {
                v.as_object_mut().unwrap().remove("format");
            }
        }
        f.write_manifest_json(&v);
        invalid_with(Manifest::read(&f.manifest_path()), "包格式不兼容");
        invalid_with(package::freeze(&f.payload()), "包格式不兼容");
        let listed = package::list(&f.transfer).unwrap();
        assert!(listed[0].manifest.is_none());
        assert!(listed[0]
            .problem
            .as_deref()
            .unwrap()
            .contains("包格式不兼容"));
    }
    // validate 自身也拒绝非 3 的格式（例如来自内存构造的清单）。
    let mut m: Manifest = serde_json::from_value(original).unwrap();
    m.format = 2;
    invalid_with(m.validate(), "包格式不兼容");
    assert_eq!(std::fs::read(f.payload()).unwrap(), frozen_before);
}

#[test]
fn manifest_with_bad_refs_is_rejected_before_reading_payload() {
    let f = Fixture::new();
    let good = f.manifest();
    let oid = good.refs[0].oid.clone();

    type Mutation<'a> = Box<dyn Fn(&mut Manifest) + 'a>;
    let cases: Vec<(&str, Mutation)> = vec![
        (
            "清单中的引用名无效",
            Box::new(|m| m.refs[0].name = "refs/remotes/x".into()),
        ),
        (
            "清单中的引用名无效",
            Box::new(|m| m.refs[0].name = "refs/heads/a..b".into()),
        ),
        (
            "清单中的引用名无效",
            Box::new(|m| m.refs[0].name = "HEAD".into()),
        ),
        (
            "清单中的对象 ID 无效",
            Box::new(|m| m.refs[0].oid = "xyz".into()),
        ),
        (
            "清单中的对象 ID 无效",
            Box::new(|m| m.refs[0].oid = oid[..39].into()),
        ),
        (
            "清单中的引用重复",
            Box::new(|m| m.refs.push(m.refs[0].clone())),
        ),
    ];
    // 载荷换成垃圾：若读取载荷会得到不同的错误。
    std::fs::write(f.payload(), b"not a bundle").unwrap();
    for (needle, mutate) in cases {
        let mut m = good.clone();
        mutate(&mut m);
        invalid_with(m.validate(), needle);
        f.write_manifest_json(&serde_json::to_value(&m).unwrap());
        invalid_with(package::freeze(&f.payload()), needle);
    }

    // 回传包只能含分支；带标签的回传清单无效。
    let mut back = good.clone();
    back.kind = Kind::Back;
    back.series = None;
    back.refs = vec![RefEntry {
        name: "refs/tags/v1".into(),
        oid,
        base: Some("main".into()),
    }];
    invalid_with(back.validate(), "回传包只能包含分支");

    // 未知字段不被静默忽略。
    let mut v = serde_json::to_value(&good).unwrap();
    v["extra"] = 1.into();
    f.write_manifest_json(&v);
    assert!(matches!(
        Manifest::read(&f.manifest_path()),
        Err(SyncError::Invalid(_))
    ));
}

#[test]
fn bundle_without_manifest_is_listed_as_missing_manifest() {
    let f = Fixture::new();
    std::fs::remove_file(f.manifest_path()).unwrap();
    let listed = package::list(&f.transfer).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].problem.as_deref(), Some("缺少清单"));
    assert!(listed[0].manifest.is_none());
    invalid_with(package::freeze(&f.payload()), "缺少清单");
}

#[test]
fn truncated_payload_is_rejected_and_frozen_copy_is_isolated() {
    let f = Fixture::new();
    let bytes = std::fs::read(f.payload()).unwrap();

    // 校验通过后介质上的文件被替换：冻结副本不受影响。
    let frozen = package::freeze(&f.payload()).unwrap();
    std::fs::write(f.payload(), b"replaced").unwrap();
    assert_eq!(std::fs::read(&frozen.path).unwrap(), bytes);
    assert_eq!(frozen.manifest, f.manifest());

    std::fs::write(f.payload(), &bytes[..bytes.len() - 1]).unwrap();
    invalid_with(package::freeze(&f.payload()), "不完整");
    // 大小相同但内容被改动。
    let mut flipped = bytes.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 0xff;
    std::fs::write(f.payload(), &flipped).unwrap();
    invalid_with(package::freeze(&f.payload()), "不完整");
}

#[test]
fn renamed_package_keeps_identity_but_mismatched_name_is_rejected() {
    let f = Fixture::new();
    let other = f.root.path().join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let m = f.manifest();

    // 改名（清单同步改名，但清单内的文件名不变）→ 冻结拒绝文件名不一致。
    std::fs::copy(f.payload(), other.join("copy.bundle")).unwrap();
    std::fs::copy(f.manifest_path(), other.join("copy.manifest.json")).unwrap();
    invalid_with(package::freeze(&other.join("copy.bundle")), "不一致");

    // 包身份与文件名、目录、创建时间无关，与内容有关。
    let mut renamed = m.clone();
    renamed.payload.file = "copy.bundle".into();
    renamed.created_at += 100;
    assert_eq!(renamed.identity(), m.identity());
    let mut changed = m.clone();
    changed.payload.sha256 = "0".repeat(64);
    assert_ne!(changed.identity(), m.identity());
}

#[test]
fn export_refuses_to_overwrite_existing_package_name() {
    let f = Fixture::new();
    let before = f.state().unwrap();
    f.remote.push_commit("main", "a.txt", "two");
    let next = package::payload_name("demo", Kind::Incr, 2, Some(&before.series));
    // 另一份同名清单已在传输目录中（例如上次手动拷入）。
    let squatter = f.transfer.join(package::manifest_name(&next));
    std::fs::write(&squatter, b"someone else's file").unwrap();
    let files = f.files();

    let err = f.export().unwrap_err();
    assert!(
        matches!(&err, SyncError::Conflict(m) if m.contains("已存在同名文件")),
        "{err:?}"
    );
    assert_eq!(std::fs::read(&squatter).unwrap(), b"someone else's file");
    assert_eq!(f.files(), files, "no staging leftovers or new files");
    assert_eq!(f.state().unwrap(), before, "seq and state unchanged");

    // 移走后重试成功，仍是 #2。
    std::fs::remove_file(&squatter).unwrap();
    assert_eq!(f.export().unwrap(), next);
    assert_eq!(f.state().unwrap().seq, 2);
}

/// 写一份与 `package::publish` 相同格式的发布日志，并模拟“载荷已移入、记录未写入”。
fn interrupt_after_rename(f: &Fixture, journal: &Path) -> (String, IntranetState) {
    let state = f.state().unwrap();
    f.remote.push_commit("main", "a.txt", "two");
    // 用真实导出生成下一个包，然后把它退回到“发布中途”的样子：
    // 记录回到旧值、清单未写、pending 标记存在、日志存在。
    let file = f.export().unwrap();
    let manifest = Manifest::read(&f.transfer.join(package::manifest_name(&file))).unwrap();
    let next_state = f.state().unwrap();
    std::fs::write(
        export::state_path(&f.mirror),
        serde_json::to_vec_pretty(&state).unwrap(),
    )
    .unwrap();
    std::fs::remove_file(f.transfer.join(package::manifest_name(&file))).unwrap();
    let staging = package::staging_dir(&f.transfer).unwrap().keep();
    std::fs::write(f.transfer.join(format!("{file}.pending")), b"").unwrap();
    let journal_json = serde_json::json!({
        "staging": staging,
        "transfer": f.transfer,
        "payload": file,
        "manifest": manifest,
        "statePath": export::state_path(&f.mirror),
        "state": next_state,
    });
    std::fs::write(journal, serde_json::to_vec_pretty(&journal_json).unwrap()).unwrap();
    assert_eq!(f.state().unwrap(), state);
    (file, next_state)
}

#[test]
fn interrupted_publish_is_recovered_without_reusing_seq() {
    let f = Fixture::new();
    let journal = f.mirror.join("offline-sync").join("export-pending.json");
    let (file, next_state) = interrupt_after_rename(&f, &journal);

    // 半成品对列表不可见。
    let listed: Vec<_> = package::list(&f.transfer)
        .unwrap()
        .into_iter()
        .map(|p| p.file)
        .collect();
    assert_eq!(listed, std::slice::from_ref(&f.file));

    assert_eq!(package::recover(&journal).unwrap(), Some(file.clone()));
    assert!(!journal.exists());
    assert!(
        package::recover(&journal).unwrap().is_none(),
        "recover is one-shot"
    );
    assert_eq!(f.state().unwrap(), next_state);
    let listed = package::list(&f.transfer).unwrap();
    assert_eq!(
        listed.iter().map(|p| p.file.as_str()).collect::<Vec<_>>(),
        [f.file.as_str(), file.as_str()]
    );
    assert!(listed.iter().all(|p| p.problem.is_none()));
    package::freeze(&f.transfer.join(&file)).unwrap();
}

#[test]
fn next_export_completes_interrupted_publish_first() {
    let f = Fixture::new();
    let journal = f.mirror.join("offline-sync").join("export-pending.json");
    let (file, next_state) = interrupt_after_rename(&f, &journal);
    assert_eq!(next_state.seq, 2);

    f.remote.push_commit("main", "a.txt", "three");
    let third = f.export().unwrap();
    assert!(!journal.exists());
    assert_ne!(third, file);
    let state = f.state().unwrap();
    assert_eq!(state.seq, 3, "interrupted #2 must not be re-allocated");
    let seqs: Vec<u32> = package::list(&f.transfer)
        .unwrap()
        .iter()
        .map(|p| p.manifest.as_ref().unwrap().seq)
        .collect();
    assert_eq!(seqs, [1, 2, 3]);
}
