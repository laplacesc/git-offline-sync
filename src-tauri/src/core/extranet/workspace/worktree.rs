//! git worktree 后端：与开发仓库共享对象和引用。

use std::path::Path;

use super::{Backend, Ctx, Record};
use crate::args;
use crate::core::error::{conflict, Result};
use crate::core::git::{repo, Git};

pub fn create(g: &Git, ctx: &Ctx, name: &str, branch: &str, start: Option<&str>) -> Result<Record> {
    let dir = ctx.root.join(ctx.project).join(name);
    if !repo::can_clone_into(&dir) {
        return conflict(format!("目录 {} 已存在且不为空", dir.display()));
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut a = args!["worktree", "add"];
    if let Some(start) = start {
        a.extend(args!["--no-track", "-b", branch, "--", &dir, start]);
    } else {
        a.extend(args!["--", &dir, branch]);
    }
    g.run(ctx.dev, a)?;
    Ok(Record {
        name: name.into(),
        backend: Backend::Worktree,
        path: dir.display().to_string(),
        branch: branch.into(),
        base: None,
        checkout: None,
        checkout_id: None,
        created_at: 0,
    })
}

/// worktree 仍被开发仓库登记且目录存在。
pub fn alive(g: &Git, dev: &Path, r: &Record) -> bool {
    Path::new(&r.path).is_dir()
        && repo::list_worktrees(g, dev)
            .unwrap_or_default()
            .iter()
            .any(|w| !w.prunable && repo::same_dir(Path::new(&w.path), Path::new(&r.path)))
}

pub fn remove(g: &Git, dev: &Path, r: &Record, stale: bool) -> Result<()> {
    if stale {
        g.run(dev, args!["worktree", "prune"])?;
        return Ok(());
    }
    // 已确认丢弃未提交修改；分支保留。
    g.run(dev, args!["worktree", "remove", "--force", "--", &r.path])?;
    Ok(())
}
