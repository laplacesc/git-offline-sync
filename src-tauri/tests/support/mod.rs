//! 集成测试共用：真实 git 命令与临时目录。
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use git_offline_sync_lib::core::git::{Git, LogEvent};

/// 丢弃日志的 Git 执行器。
pub fn quiet() -> Git<'static> {
    static LOG: fn(LogEvent) = |_| {};
    Git::new(None, &LOG)
}

/// 运行 git 并断言成功，返回去掉首尾空白的 stdout。
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_raw(dir, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn git_raw(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
}

/// 写文件、提交，返回新提交 ID。
pub fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", text]);
    git(dir, &["rev-parse", "HEAD"])
}

/// 本地裸仓库充当 GitLab，并带一个已推送 `main` 的开发克隆。
pub struct Remote {
    pub bare: PathBuf,
    pub seed: PathBuf,
}

impl Remote {
    pub fn new(root: &Path) -> Self {
        let bare = root.join("gitlab.git");
        let seed = root.join("seed");
        git(
            root,
            &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
        );
        git(
            root,
            &[
                "clone",
                "-q",
                bare.to_str().unwrap(),
                seed.to_str().unwrap(),
            ],
        );
        git(&seed, &["checkout", "-qB", "main"]);
        commit(&seed, "a.txt", "one");
        git(&seed, &["push", "-q", "origin", "main"]);
        Self { bare, seed }
    }

    pub fn url(&self) -> String {
        self.bare.to_str().unwrap().to_string()
    }

    /// 在 `branch` 上追加提交并推送。
    pub fn push_commit(&self, branch: &str, file: &str, text: &str) -> String {
        git(&self.seed, &["checkout", "-qB", branch]);
        let oid = commit(&self.seed, file, text);
        git(&self.seed, &["push", "-q", "origin", branch]);
        oid
    }
}

/// 把载荷与清单从一个传输目录拷到另一个。
pub fn carry(file: &str, from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for name in [
        file.to_string(),
        git_offline_sync_lib::core::package::manifest_name(file),
    ] {
        std::fs::copy(from.join(&name), to.join(&name)).unwrap();
    }
}
