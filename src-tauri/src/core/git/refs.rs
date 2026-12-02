//! 引用事务：一次性、带旧值校验（CAS）地替换一组引用，并锁定工作树 HEAD。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::{repo, Git};
use crate::core::error::{conflict, Result};

/// 一条引用变更：`old = None` 表示创建，`new = None` 表示删除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefUpdate {
    pub name: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// `update-ref --stdin` 脚本；每条都带旧值，外部并发修改会让整个事务失败。
pub fn script(updates: &[RefUpdate]) -> String {
    let mut s = String::new();
    for u in updates {
        match (&u.old, &u.new) {
            (Some(old), Some(new)) => s.push_str(&format!("update {} {new} {old}\n", u.name)),
            (None, Some(new)) => s.push_str(&format!("create {} {new}\n", u.name)),
            (Some(old), None) => s.push_str(&format!("delete {} {old}\n", u.name)),
            (None, None) => {}
        }
    }
    s
}

/// 从 `before` 变到 `wanted` 所需的变更（不变的引用不出现）。
pub fn diff(
    before: &BTreeMap<String, String>,
    wanted: &BTreeMap<String, String>,
) -> Vec<RefUpdate> {
    let mut out = Vec::new();
    for (name, new) in wanted {
        match before.get(name) {
            Some(old) if old == new => {}
            old => out.push(RefUpdate {
                name: name.clone(),
                old: old.cloned(),
                new: Some(new.clone()),
            }),
        }
    }
    for (name, old) in before {
        if !wanted.contains_key(name) {
            out.push(RefUpdate {
                name: name.clone(),
                old: Some(old.clone()),
                new: None,
            });
        }
    }
    out
}

/// 原子执行一组引用变更；`validate` 在 Git 持有全部引用锁之后、提交之前运行。
pub fn apply(
    g: &Git,
    repo_dir: &Path,
    updates: &[RefUpdate],
    validate: &(dyn Fn() -> Result<()> + Sync),
) -> Result<()> {
    if updates.is_empty() {
        return validate();
    }
    g.ref_transaction(repo_dir, &script(updates), validate)
}

/// 所有非裸工作树的 git 目录，以及正在使用 `branch` 的工作树路径
/// （检出、bisect、rebase 中都算占用）。
pub fn branch_heads(g: &Git, work: &Path, branch: &str) -> Result<(Vec<PathBuf>, Option<String>)> {
    let mut heads = Vec::new();
    let mut occupied_path = None;
    for tree in repo::list_worktrees(g, work)?
        .into_iter()
        .filter(|t| !t.bare && !t.prunable)
    {
        let gd = repo::git_dir(g, Path::new(&tree.path))?.canonicalize()?;
        let mut occupied = tree.branch.as_deref() == Some(branch);
        for state in [
            "BISECT_START",
            "rebase-merge/head-name",
            "rebase-apply/head-name",
        ] {
            match fs::read_to_string(gd.join(state)) {
                Ok(name) => occupied |= name.trim().trim_start_matches("refs/heads/") == branch,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        if occupied {
            occupied_path = Some(tree.path);
        }
        heads.push(gd);
    }
    heads.sort();
    Ok((heads, occupied_path))
}

/// 写入一个未被任何工作树使用的分支时，锁住所有 HEAD，防止期间被检出。
pub fn unoccupied_heads(g: &Git, work: &Path, branch: &str) -> Result<Vec<PathBuf>> {
    let (heads, occupied) = branch_heads(g, work, branch)?;
    if let Some(path) = occupied {
        return conflict(format!(
            "分支 {branch} 正被工作树使用（{path}），请先在该工作树中切换分支"
        ));
    }
    Ok(heads)
}

/// 嵌套地为每个工作树持有 `verify HEAD` 事务锁，然后执行 `action`。
pub fn with_locked_heads(
    g: &Git,
    heads: &[PathBuf],
    action: &(dyn Fn() -> Result<()> + Sync),
) -> Result<()> {
    let Some((gd, rest)) = heads.split_first() else {
        return action();
    };
    let oid = repo::rev_parse(g, gd, "HEAD")?;
    g.ref_transaction(gd, &format!("verify HEAD {oid}\n"), &|| {
        with_locked_heads(g, rest, action)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_produces_cas_script() {
        let before: BTreeMap<_, _> = [
            ("refs/heads/a".to_string(), "1".to_string()),
            ("refs/heads/b".to_string(), "2".to_string()),
            ("refs/heads/c".to_string(), "3".to_string()),
        ]
        .into();
        let wanted: BTreeMap<_, _> = [
            ("refs/heads/a".to_string(), "1".to_string()),
            ("refs/heads/b".to_string(), "9".to_string()),
            ("refs/tags/t".to_string(), "4".to_string()),
        ]
        .into();
        assert_eq!(
            script(&diff(&before, &wanted)),
            "update refs/heads/b 9 2\ncreate refs/tags/t 4\ndelete refs/heads/c 3\n"
        );
    }
}
