//! 仓库查询：引用、提交、工作树、身份。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;

use super::Git;
use crate::args;
use crate::core::error::{invalid, Result};

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    pub sha: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    /// 检出的分支（detached HEAD 时为 None）。
    pub branch: Option<String>,
    pub bare: bool,
    /// 主工作树（`git worktree list` 的第一条）。
    pub main: bool,
    /// 目录已不存在（等待 `worktree prune`）。
    pub prunable: bool,
}

pub fn is_nonempty_dir(p: &Path) -> bool {
    fs::read_dir(p)
        .map(|mut d| d.next().is_some())
        .unwrap_or(false)
}

/// 不存在或为空的真实目录（不能是符号链接或文件）。
pub fn can_clone_into(dir: &Path) -> bool {
    match fs::symlink_metadata(dir) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(meta) => meta.is_dir() && !is_nonempty_dir(dir),
    }
}

pub fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn git_dir(g: &Git, repo: &Path) -> Result<PathBuf> {
    let out = g.query(repo, args!["rev-parse", "--absolute-git-dir"])?;
    Ok(PathBuf::from(out.trim()))
}

/// 所有工作树共享的 git 目录（绝对路径）。
pub fn common_dir(g: &Git, repo: &Path) -> Result<PathBuf> {
    let out = g.query(repo, args!["rev-parse", "--git-common-dir"])?;
    let p = PathBuf::from(out.trim());
    Ok(if p.is_absolute() { p } else { repo.join(p) })
}

/// 仓库锁的目标：普通仓库锁主工作树（锁文件在其同级），不能锁 `.git`，
/// 否则锁文件会成为工作树里的未跟踪文件。
pub fn lock_target(g: &Git, repo: &Path) -> Result<PathBuf> {
    let common = common_dir(g, repo)?;
    Ok(match common.parent() {
        Some(root) if common.file_name() == Some(std::ffi::OsStr::new(".git")) => {
            root.to_path_buf()
        }
        _ => common,
    })
}

pub fn is_bare(g: &Git, repo: &Path) -> Result<bool> {
    Ok(g.query(repo, args!["rev-parse", "--is-bare-repository"])?
        .trim()
        == "true")
}

pub fn is_repo(g: &Git, dir: &Path) -> bool {
    dir.is_dir()
        && g.exec(Some(dir), &args!["rev-parse", "--git-dir"], None, false)
            .map(|o| o.ok())
            .unwrap_or(false)
}

/// 非裸仓库的主工作树根目录就是 `dir` 本身。
pub fn is_worktree_root(g: &Git, dir: &Path) -> bool {
    g.exec(
        Some(dir),
        &args!["rev-parse", "--show-toplevel"],
        None,
        false,
    )
    .ok()
    .filter(|o| o.ok())
    .is_some_and(|o| same_dir(Path::new(o.stdout.trim()), dir))
}

pub fn config_get(g: &Git, repo: &Path, key: &str) -> Option<String> {
    g.exec(Some(repo), &args!["config", "--get", key], None, false)
        .ok()
        .filter(|o| o.ok())
        .map(|o| o.stdout.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn config_get_all(g: &Git, repo: &Path, key: &str) -> Vec<String> {
    g.exec(Some(repo), &args!["config", "--get-all", key], None, false)
        .ok()
        .filter(|o| o.ok())
        .map(|o| {
            o.stdout
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// 解析 `git worktree list --porcelain -z`：主仓库和所有 linked worktree。
pub fn list_worktrees(g: &Git, repo: &Path) -> Result<Vec<Worktree>> {
    let out = g.query(repo, args!["worktree", "list", "--porcelain", "-z"])?;
    Ok(parse_worktrees(&out))
}

fn parse_worktrees(out: &str) -> Vec<Worktree> {
    let mut all: Vec<Worktree> = Vec::new();
    let mut cur: Option<Worktree> = None;
    // NUL 分隔字段，路径里的空格、换行都是路径的一部分。
    for field in out.split('\0') {
        if let Some(path) = field.strip_prefix("worktree ") {
            if let Some(w) = cur.take() {
                all.push(w);
            }
            cur = Some(Worktree {
                path: path.to_string(),
                branch: None,
                bare: false,
                main: all.is_empty(),
                prunable: false,
            });
        } else if let Some(w) = cur.as_mut() {
            if field == "bare" {
                w.bare = true;
            } else if field == "prunable" || field.starts_with("prunable ") {
                w.prunable = true;
            } else if let Some(b) = field.strip_prefix("branch ") {
                w.branch = Some(b.trim_start_matches("refs/heads/").to_string());
            }
        }
    }
    if let Some(w) = cur.take() {
        all.push(w);
    }
    all
}

/// 工作树里未提交的修改（含未忽略的未跟踪文件），`status --porcelain` 的每一行。
pub fn worktree_changes(g: &Git, dir: &Path) -> Result<Vec<String>> {
    let out = g.query(
        dir,
        args!["status", "--porcelain", "--untracked-files=normal"],
    )?;
    Ok(out
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect())
}

/// 有未提交修改的工作树。取不到状态的工作树（目录已删）跳过。
pub fn dirty_worktrees(g: &Git, repo: &Path) -> Vec<Worktree> {
    list_worktrees(g, repo)
        .unwrap_or_default()
        .into_iter()
        .filter(|w| !w.bare && !w.prunable)
        .filter(|w| {
            worktree_changes(g, Path::new(&w.path))
                .map(|c| !c.is_empty())
                .unwrap_or(false)
        })
        .collect()
}

/// 工作树上正在进行的 rebase / merge / am 等操作。
fn in_progress(g: &Git, dir: &Path) -> Option<&'static str> {
    let gd = git_dir(g, dir).ok()?;
    [
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("BISECT_LOG", "bisect"),
    ]
    .into_iter()
    .find(|(f, _)| gd.join(f).exists())
    .map(|(_, op)| op)
}

/// 工作树可安全移动 HEAD：非裸、无进行中的操作、无未提交修改。
pub fn ensure_worktree_clean(g: &Git, dir: &Path) -> Result<()> {
    if is_bare(g, dir)? {
        return invalid(format!("{} 是裸仓库", dir.display()));
    }
    if let Some(op) = in_progress(g, dir) {
        return crate::core::error::conflict(format!(
            "{} 有未完成的 {op}，请先在该工作树中完成或中止",
            dir.display()
        ));
    }
    let changes = worktree_changes(g, dir)?;
    if !changes.is_empty() {
        return crate::core::error::conflict(format!(
            "{} 有未提交的修改，请先提交或暂存：\n{}",
            dir.display(),
            changes.join("\n")
        ));
    }
    Ok(())
}

pub fn current_branch(g: &Git, repo: &Path) -> Option<String> {
    g.exec(
        Some(repo),
        &args!["symbolic-ref", "--short", "-q", "HEAD"],
        None,
        false,
    )
    .ok()
    .filter(|o| o.ok())
    .map(|o| o.stdout.trim().to_string())
    .filter(|s| !s.is_empty())
}

/// 解析为提交；不存在时返回 `None`，不写错误日志（用于“分支可能不存在”的探测）。
pub fn resolve(g: &Git, repo: &Path, rev: &str) -> Option<String> {
    g.exec(
        Some(repo),
        &args![
            "rev-parse",
            "--verify",
            "--quiet",
            format!("{rev}^{{commit}}")
        ],
        None,
        false,
    )
    .ok()
    .filter(|o| o.ok())
    .map(|o| o.stdout.trim().to_string())
    .filter(|s| !s.is_empty())
}

pub fn rev_exists(g: &Git, repo: &Path, rev: &str) -> bool {
    resolve(g, repo, rev).is_some()
}

pub fn rev_parse(g: &Git, repo: &Path, rev: &str) -> Result<String> {
    Ok(g.query(
        repo,
        args!["rev-parse", "--verify", format!("{rev}^{{commit}}")],
    )?
    .trim()
    .to_string())
}

pub fn is_ancestor(g: &Git, repo: &Path, ancestor: &str, descendant: &str) -> Result<bool> {
    let out = g.exec(
        Some(repo),
        &args!["merge-base", "--is-ancestor", ancestor, descendant],
        None,
        false,
    )?;
    match out.code {
        0 => Ok(true),
        1 => Ok(false),
        _ => Err(crate::core::error::SyncError::Git {
            cmd: format!("git merge-base --is-ancestor {ancestor} {descendant}"),
            code: out.code,
            stderr: out.stderr.trim().to_string(),
        }),
    }
}

/// 仓库身份：给定引用最早的根提交（按字典序取最小，保证两端一致）。
pub fn repo_id(g: &Git, repo: &Path, base_ref: &str) -> Result<String> {
    let out = g.query(repo, args!["rev-list", "--max-parents=0", base_ref])?;
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .min()
        .map(str::to_string)
        .map_or_else(
            || invalid(format!("无法确定仓库身份：{base_ref} 没有根提交")),
            Ok,
        )
}

/// `for-each-ref` 结果：引用名 → 对象。
pub fn list_refs(g: &Git, repo: &Path, patterns: &[&str]) -> Result<BTreeMap<String, String>> {
    let mut a = args!["for-each-ref", "--format=%(refname) %(objectname)"];
    a.extend(patterns.iter().map(|p| p.into()));
    let out = g.query(repo, a)?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let (name, sha) = l.trim().split_once(' ')?;
            Some((name.to_string(), sha.to_string()))
        })
        .collect())
}

/// 公开引用快照：所有分支与标签。
pub fn public_refs(g: &Git, repo: &Path) -> Result<BTreeMap<String, String>> {
    list_refs(g, repo, &["refs/heads", "refs/tags"])
}

/// 给定对象中哪些在仓库里存在（批量，一次调用）。
pub fn existing_objects(g: &Git, repo: &Path, shas: &[String]) -> Result<Vec<String>> {
    if shas.is_empty() {
        return Ok(vec![]);
    }
    let input = shas.join("\n") + "\n";
    let out = g.query_stdin(repo, args!["cat-file", "--batch-check"], &input)?;
    Ok(out
        .lines()
        .filter(|l| !l.ends_with(" missing"))
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect())
}

pub fn commits_between(g: &Git, repo: &Path, from: &str, to: &str) -> Result<Vec<CommitInfo>> {
    let range = if from.is_empty() {
        to.to_string()
    } else {
        format!("{from}..{to}")
    };
    let out = g.query(
        repo,
        args![
            "log",
            "--format=%H%x1f%an%x1f%ae%x1f%ad%x1f%s",
            "--date=format:%Y-%m-%d %H:%M",
            "--max-count=500",
            range
        ],
    )?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let mut p = l.split('\x1f');
            Some(CommitInfo {
                sha: p.next()?.to_string(),
                author: p.next()?.to_string(),
                email: p.next()?.to_string(),
                date: p.next()?.to_string(),
                subject: p.next().unwrap_or("").to_string(),
            })
        })
        .collect())
}

pub fn count_commits(g: &Git, repo: &Path, range: &str) -> Result<u32> {
    let out = g.query(repo, args!["rev-list", "--count", range])?;
    Ok(out.trim().parse().unwrap_or(0))
}

pub fn last_commit(g: &Git, repo: &Path, rev: &str) -> Option<CommitInfo> {
    let out = g
        .query(
            repo,
            args![
                "log",
                "-1",
                "--format=%H%x1f%an%x1f%ae%x1f%ad%x1f%s",
                "--date=format:%Y-%m-%d %H:%M",
                format!("{rev}^{{commit}}")
            ],
        )
        .ok()?;
    let mut p = out.trim_end().split('\x1f');
    Some(CommitInfo {
        sha: p.next()?.to_string(),
        author: p.next()?.to_string(),
        email: p.next()?.to_string(),
        date: p.next()?.to_string(),
        subject: p.next().unwrap_or("").to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_worktrees() {
        let out = "worktree /a b\0HEAD 1\0branch refs/heads/main\0\0worktree /c\0HEAD 2\0detached\0prunable gitdir file points to non-existent location\0\0";
        let w = parse_worktrees(out);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].path, "/a b");
        assert!(w[0].main);
        assert_eq!(w[0].branch.as_deref(), Some("main"));
        assert!(!w[1].main);
        assert!(w[1].prunable);
        assert_eq!(w[1].branch, None);
    }
}
