//! 外网测试共用：GitLab → 内网镜像出包 → 外网镜像导入 → 开发仓库同步。
//! 用法：`mod support; #[path = "support/lab.rs"] mod lab;`
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use git_offline_sync_lib::core::error::Result;
use git_offline_sync_lib::core::extranet::dev_repo::{self, Identity};
use git_offline_sync_lib::core::extranet::mirror_import::{
    self, ExtranetState, ImportConfirmation, ImportOutcome, ImportPreview,
};
use git_offline_sync_lib::core::git::{repo, Git};
use git_offline_sync_lib::core::intranet::export::{self, ExportOutcome, ExportSpec};
use git_offline_sync_lib::core::package::Kind;
use tempfile::TempDir;

use crate::support::{carry, quiet, Remote};

pub const PROJECT: &str = "demo";
pub const IDENTITY: Identity<'static> = Identity {
    name: "外网",
    email: "ext@example.com",
};

/// 内网导出的一个包。
#[derive(Debug, Clone)]
pub struct Pkg {
    pub file: String,
    pub kind: Kind,
    pub seq: u32,
    pub series: String,
}

pub struct Lab {
    pub root: TempDir,
    pub g: Git<'static>,
    pub remote: Remote,
    pub mainline: String,
    pub in_mirror: PathBuf,
    pub in_transfer: PathBuf,
    pub ex_mirror: PathBuf,
    pub ex_transfer: PathBuf,
    pub dev: PathBuf,
}

impl Lab {
    /// GitLab（`main`）与已建立的内网镜像。
    pub fn new() -> Self {
        Self::with_mainline("main")
    }

    pub fn with_mainline(mainline: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let remote = Remote::new(root.path());
        if mainline != "main" {
            remote.push_commit(mainline, "mainline.txt", mainline);
        }
        let d = |n: &str| root.path().join(n);
        let lab = Lab {
            g: quiet(),
            remote,
            mainline: mainline.to_string(),
            in_mirror: d("in-mirror"),
            in_transfer: d("in-transfer"),
            ex_mirror: d("ex-mirror"),
            ex_transfer: d("ex-transfer"),
            dev: d("dev"),
            root,
        };
        std::fs::create_dir_all(&lab.in_transfer).unwrap();
        std::fs::create_dir_all(&lab.ex_transfer).unwrap();
        export::create_mirror(&lab.g, &lab.remote.url(), &lab.in_mirror).unwrap();
        lab
    }

    /// 导入全量包并克隆开发仓库。
    pub fn ready() -> Self {
        let lab = Self::new();
        let full = lab.export(false);
        lab.import(&full.file, None).unwrap();
        lab.sync_dev().unwrap();
        lab
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// 另建一个内网镜像（内网重装 → 新的序号组）。
    pub fn intranet_mirror(&self, name: &str) -> PathBuf {
        let mirror = self.path(name);
        export::create_mirror(&self.g, &self.remote.url(), &mirror).unwrap();
        mirror
    }

    /// 从指定内网镜像拉取并导出到内网传输目录；不拷到外网。
    pub fn export_from(&self, mirror: &Path, project: &str, force_full: bool) -> Pkg {
        let spec = ExportSpec {
            project,
            mainline: &self.mainline,
            mirror,
            transfer: &self.in_transfer,
            fetch: true,
            force_full,
        };
        match export::export(&self.g, &spec).unwrap() {
            ExportOutcome::Exported {
                file,
                kind,
                seq,
                series,
                ..
            } => Pkg {
                file,
                kind,
                seq,
                series,
            },
            ExportOutcome::NothingToSync => panic!("expected a package"),
        }
    }

    /// 从默认内网镜像导出，不拷到外网。
    pub fn export_only(&self, force_full: bool) -> Pkg {
        self.export_from(&self.in_mirror, PROJECT, force_full)
    }

    /// 从默认内网镜像导出，并拷到外网传输目录。
    pub fn export(&self, force_full: bool) -> Pkg {
        let p = self.export_only(force_full);
        self.carry(&p.file);
        p
    }

    pub fn carry(&self, file: &str) {
        carry(file, &self.in_transfer, &self.ex_transfer);
    }

    /// GitLab 主线上追加一个提交（先切回主线，避免带上其他分支的提交）。
    pub fn bump(&self, text: &str) -> String {
        crate::support::git(&self.remote.seed, &["checkout", "-q", &self.mainline]);
        self.remote.push_commit(&self.mainline, "main.txt", text)
    }

    pub fn payload(&self, file: &str) -> PathBuf {
        self.ex_transfer.join(file)
    }

    pub fn import(
        &self,
        file: &str,
        confirmation: Option<&ImportConfirmation>,
    ) -> Result<ImportOutcome> {
        mirror_import::import(
            &self.g,
            &self.ex_mirror,
            &self.payload(file),
            PROJECT,
            confirmation,
        )
    }

    pub fn preview(&self, file: &str) -> ImportPreview {
        mirror_import::preview(&self.g, &self.ex_mirror, &self.payload(file), PROJECT).unwrap()
    }

    pub fn state(&self) -> Option<ExtranetState> {
        mirror_import::load_state(&self.ex_mirror).unwrap()
    }

    pub fn mirror_refs(&self) -> BTreeMap<String, String> {
        repo::public_refs(&self.g, &self.ex_mirror).unwrap()
    }

    pub fn intranet_refs(&self) -> BTreeMap<String, String> {
        repo::public_refs(&self.g, &self.in_mirror).unwrap()
    }

    pub fn sync_dev(&self) -> Result<()> {
        dev_repo::sync(&self.g, &self.dev, &self.ex_mirror, &IDENTITY)
    }
}
