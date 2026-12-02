//! 外网唯一的开发仓库：从镜像克隆、同步远程跟踪分支。

use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use super::mirror_import::{is_ext_mirror, require_mirror};
use crate::args;
use crate::core::error::{conflict, invalid, Result};
use crate::core::git::{repo, Git};
use crate::core::store::OperationLock;

/// 推送地址占位：任何 `git push origin` 都会失败。
pub const PUSH_DISABLED: &str = "OFFLINE-SYNC-PUSH-TO-MIRROR-DISABLED";

#[derive(Debug, Clone)]
pub struct Identity<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DevRepoStatus {
    /// 仓库存在且 origin 指向配置的镜像。
    pub ready: bool,
    /// 不可用原因。
    pub problem: Option<String>,
    pub current_branch: Option<String>,
    /// 有未提交修改的工作树路径。
    pub dirty: Vec<String>,
    /// 远程跟踪分支落后于镜像的数量（需要同步）。
    pub behind_mirror: u32,
}

/// 解析 origin 地址（相对路径以开发仓库为基准，支持 file://）。
fn resolve_url(dev: &Path, url: &str) -> PathBuf {
    let raw = url.strip_prefix("file://").unwrap_or(url);
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        dev.join(p)
    }
}

/// 开发仓库是非裸仓库根目录，origin 只有一个地址且指向所配置的镜像。
pub fn validate(g: &Git, dev: &Path, mirror: &Path) -> Result<()> {
    if !repo::is_repo(g, dev) {
        return invalid(format!("{} 不是 Git 仓库", dev.display()));
    }
    if repo::is_bare(g, dev)? || !repo::is_worktree_root(g, dev) {
        return invalid(format!("{} 不是开发仓库的根目录", dev.display()));
    }
    let urls = repo::config_get_all(g, dev, "remote.origin.url");
    let [url] = urls.as_slice() else {
        return conflict("开发仓库的 origin 必须只有一个地址");
    };
    if !repo::same_dir(&resolve_url(dev, url), mirror) {
        return conflict("开发仓库的 origin 没有指向所配置的外网镜像，已拒绝同步");
    }
    Ok(())
}

fn configure(g: &Git, dev: &Path, id: &Identity) -> Result<()> {
    g.run(
        dev,
        args!["remote", "set-url", "--push", "origin", PUSH_DISABLED],
    )?;
    if !id.name.trim().is_empty() {
        g.run(dev, args!["config", "user.name", id.name.trim()])?;
    }
    if !id.email.trim().is_empty() {
        g.run(dev, args!["config", "user.email", id.email.trim()])?;
    }
    Ok(())
}

/// 同步开发仓库：不存在时从镜像克隆；存在时只更新远程跟踪分支与标签。
pub fn sync(g: &Git, dev: &Path, mirror: &Path, id: &Identity) -> Result<()> {
    require_mirror(g, mirror)?;
    let _lock = OperationLock::acquire(dev)?;
    if repo::can_clone_into(dev) {
        g.run_nocwd(args!["clone", "--", mirror, dev])?;
        configure(g, dev, id)?;
        return Ok(());
    }
    validate(g, dev, mirror)?;
    g.run(
        dev,
        args![
            "fetch",
            "--no-tags",
            "--prune",
            "--prune-tags",
            "--refmap=",
            "origin",
            "+refs/heads/*:refs/remotes/origin/*",
            "+refs/tags/*:refs/tags/*"
        ],
    )?;
    // 推送地址被人为改回时重新禁用。
    if repo::config_get(g, dev, "remote.origin.pushurl").as_deref() != Some(PUSH_DISABLED) {
        g.run(
            dev,
            args!["remote", "set-url", "--push", "origin", PUSH_DISABLED],
        )?;
    }
    Ok(())
}

pub fn status(g: &Git, dev: &Path, mirror: &Path) -> DevRepoStatus {
    let not_ready = |problem: String| DevRepoStatus {
        ready: false,
        problem: Some(problem),
        current_branch: None,
        dirty: vec![],
        behind_mirror: 0,
    };
    if repo::can_clone_into(dev) {
        return not_ready("开发仓库尚未创建，导入全量包后会自动克隆".into());
    }
    if let Err(e) = validate(g, dev, mirror) {
        return not_ready(e.to_string());
    }
    let behind = if is_ext_mirror(g, mirror) {
        let mirror_refs = repo::list_refs(g, mirror, &["refs/heads"]).unwrap_or_default();
        let tracking = repo::list_refs(g, dev, &["refs/remotes/origin"]).unwrap_or_default();
        let mut n = mirror_refs
            .iter()
            .filter(|(name, oid)| {
                let t = name.replacen("refs/heads/", "refs/remotes/origin/", 1);
                tracking.get(&t) != Some(oid)
            })
            .count();
        n += tracking
            .keys()
            .filter(|t| !t.ends_with("/HEAD"))
            .filter(|t| {
                !mirror_refs.contains_key(&t.replacen("refs/remotes/origin/", "refs/heads/", 1))
            })
            .count();
        n as u32
    } else {
        0
    };
    DevRepoStatus {
        ready: true,
        problem: None,
        current_branch: repo::current_branch(g, dev),
        dirty: repo::dirty_worktrees(g, dev)
            .into_iter()
            .map(|w| w.path)
            .collect(),
        behind_mirror: behind,
    }
}
