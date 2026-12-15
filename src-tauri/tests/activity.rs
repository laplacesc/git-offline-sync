//! 活动记录：真实 Git 命令经 `Recorder` 收集后落盘的内容。

mod support;

use git_offline_sync_lib::core::activity::{self, Outcome, Recorder};
use git_offline_sync_lib::core::error::Result;
use git_offline_sync_lib::core::git::{Git, LogEvent};
use git_offline_sync_lib::core::intranet::export::{self, ExportSpec};
use support::Remote;

/// 与 `commands::mutate` 相同的接线：logger 经 Recorder，结束后写记录。
fn record<T: activity::Summarize>(
    dir: &std::path::Path,
    label: &str,
    f: impl FnOnce(&Git) -> Result<T>,
) -> Result<T> {
    let recorder = std::sync::Arc::new(Recorder::new(1));
    let r = recorder.clone();
    let logger = move |mut e: LogEvent| r.observe(&mut e);
    let git = Git::new(None, &logger);
    let result = f(&git);
    activity::append(dir, "p1", recorder.finish(label, &result)).unwrap();
    result
}

#[test]
fn export_record_has_commands_and_business_summary() {
    let root = tempfile::tempdir().unwrap();
    let remote = Remote::new(root.path());
    let mirror = root.path().join("mirror");
    let transfer = root.path().join("transfer");
    std::fs::create_dir_all(&transfer).unwrap();
    export::create_mirror(&support::quiet(), &remote.url(), &mirror).unwrap();

    let config = root.path().join("cfg");
    record(&config, "导出更新包", |g| {
        export::export(
            g,
            &ExportSpec {
                project: "demo",
                mainline: "main",
                mirror: &mirror,
                transfer: &transfer,
                fetch: true,
                force_full: false,
            },
        )
    })
    .unwrap();

    let list = activity::list(&config, "p1").unwrap();
    assert_eq!(list.len(), 1);
    let rec = &list[0];
    assert_eq!(rec.outcome, Outcome::Ok);
    assert!(rec.commands.len() > 2, "{:?}", rec.commands);
    assert!(rec
        .commands
        .iter()
        .all(|c| c.code == Some(0) && c.duration_ms.is_some()));
    assert!(rec
        .commands
        .iter()
        .any(|c| c.text.contains("remote update")));
    let detail = rec.detail.as_ref().expect("business summary");
    assert!(
        detail.summary.starts_with("#1 · 全量"),
        "{}",
        detail.summary
    );
}

#[test]
fn failed_operation_keeps_error_and_never_stores_url_tokens() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("cfg");
    let url = "http://oauth2:tok123secret@127.0.0.1:1/x.git";
    record::<()>(&config, "创建内网镜像", |g| {
        export::create_mirror(g, url, &root.path().join("m")).map(|_| ())
    })
    .unwrap_err();

    let rec = &activity::list(&config, "p1").unwrap()[0];
    assert_eq!(rec.outcome, Outcome::Failed);
    assert!(
        rec.commands.iter().any(|c| c.code.is_some_and(|c| c != 0)),
        "{:?}",
        rec.commands
    );
    let file = std::fs::read_to_string(config.join("activity/p1.json")).unwrap();
    assert!(
        !file.contains("tok123secret"),
        "token leaked into activity file"
    );
}
