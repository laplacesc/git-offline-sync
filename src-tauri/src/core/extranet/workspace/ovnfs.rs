//! ovnfs 后端：写时复制的 checkout，拥有独立的 git 引用副本。
//!
//! 只使用 `new` / `ls` / `rm`；提交通过 `git fetch` 收回，从不使用 `ovnfs land/apply`。

use std::path::Path;

use super::{Backend, Ctx, Record};
use crate::args;
use crate::core::error::{conflict, invalid, Result};
use crate::core::git::refs::RefUpdate;
use crate::core::git::{refs, repo, Git};
use crate::core::ovnfs::Checkout;

use super::HarvestOutcome;

/// ovnfs 名称全局唯一且只允许小写，加上项目前缀。
fn checkout_name(project: &str, name: &str) -> String {
    let p: String = project
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{}-{name}", p.trim_matches(['-', '.']))
}

pub fn create(g: &Git, ctx: &Ctx, name: &str, branch: &str, start: Option<&str>) -> Result<Record> {
    let ovnfs = ctx.ovnfs()?;
    let created = start
        .map(|start| -> Result<String> {
            let target = format!("refs/heads/{branch}");
            refs::apply(
                g,
                ctx.dev,
                &[RefUpdate {
                    name: target,
                    old: None,
                    new: Some(start.into()),
                }],
                &|| Ok(()),
            )?;
            Ok(start.into())
        })
        .transpose()?;
    let cname = checkout_name(ctx.project, name);
    match ovnfs.new_checkout(g, ctx.dev, &cname, branch) {
        Ok(c) => Ok(Record {
            name: name.into(),
            backend: Backend::Ovnfs,
            path: c.path,
            branch: branch.into(),
            base: None,
            checkout: Some(c.name),
            checkout_id: Some(c.id),
            created_at: 0,
        }),
        Err(e) => {
            // 撤销刚创建、尚未被使用的分支。
            if let Some(oid) = created {
                let _ = refs::apply(
                    g,
                    ctx.dev,
                    &[RefUpdate {
                        name: format!("refs/heads/{branch}"),
                        old: Some(oid),
                        new: None,
                    }],
                    &|| Ok(()),
                );
            }
            Err(e)
        }
    }
}

pub fn alive(list: &[Checkout], r: &Record) -> bool {
    list.iter()
        .any(|c| Some(&c.id) == r.checkout_id.as_ref() && Path::new(&c.path).is_dir())
}

/// 让 checkout 中的 `origin/*` 和标签与开发仓库一致；不动分支、暂存区和文件。
pub fn refresh(g: &Git, dev: &Path, r: &Record) -> Result<()> {
    let dir = Path::new(&r.path);
    if !dir.is_dir() {
        return invalid(format!("工作区 {} 的目录已不存在", r.name));
    }
    g.run(
        dir,
        args![
            "fetch",
            "--no-tags",
            "--prune",
            "--no-write-fetch-head",
            "--",
            dev,
            "+refs/remotes/origin/*:refs/remotes/origin/*",
            "+refs/tags/*:refs/tags/*"
        ],
    )?;
    g.info(format!("已刷新工作区 {} 的基线", r.name));
    Ok(())
}

fn count_not_origin(g: &Git, dir: &Path, head: &str) -> Result<u32> {
    Ok(g.query(
        dir,
        args!["rev-list", "--count", head, "--not", "--remotes=origin"],
    )?
    .trim()
    .parse()
    .unwrap_or(0))
}

/// (尚未收回的提交数, 开发仓库分支是否有工作区没有的提交)。
pub fn unharvested(g: &Git, dev: &Path, r: &Record) -> Result<(u32, bool)> {
    let dir = Path::new(&r.path);
    let Ok(head) = repo::rev_parse(g, dir, &format!("refs/heads/{}", r.branch)) else {
        return Ok((0, false));
    };
    match repo::rev_parse(g, dev, &format!("refs/heads/{}", r.branch)).ok() {
        Some(d) if d == head => Ok((0, false)),
        Some(d) if repo::rev_exists(g, dir, &d) => Ok((
            repo::count_commits(g, dir, &format!("{d}..{head}"))?,
            !repo::is_ancestor(g, dir, &d, &head)?,
        )),
        // 开发仓库分支的提交不在工作区里：已分叉。
        Some(_) => Ok((count_not_origin(g, dir, &head)?, true)),
        None => Ok((count_not_origin(g, dir, &head)?, false)),
    }
}

pub fn harvest(g: &Git, dev: &Path, r: &Record) -> Result<HarvestOutcome> {
    let dir = Path::new(&r.path);
    if !dir.is_dir() {
        return invalid(format!("工作区 {} 的目录已不存在", r.name));
    }
    let uncommitted = repo::worktree_changes(g, dir)?.len() as u32;
    let new = repo::rev_parse(g, dir, &format!("refs/heads/{}", r.branch))?;
    let target = format!("refs/heads/{}", r.branch);
    let heads = refs::unoccupied_heads(g, dev, &r.branch)?;
    let old = repo::rev_parse(g, dev, &target).ok();
    if old.as_deref() == Some(new.as_str()) {
        return Ok(HarvestOutcome {
            branch: r.branch.clone(),
            old,
            new,
            commits: 0,
            uncommitted,
        });
    }
    // 先取到私有引用，核对后再用 CAS 更新分支。
    let temp = format!("refs/offline-sync/harvest/{}", r.name);
    g.run(
        dev,
        args![
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--",
            dir,
            format!("+{target}:{temp}")
        ],
    )?;
    let result = (|| -> Result<HarvestOutcome> {
        if repo::rev_parse(g, dev, &temp)? != new {
            return conflict("工作区分支在收回过程中发生变化，请重试");
        }
        if let Some(old) = &old {
            if !repo::is_ancestor(g, dev, old, &new)? {
                return conflict(format!(
                    "开发仓库的 {} 有工作区中没有的提交，已拒绝收回；请先在工作区中整合这些提交",
                    r.branch
                ));
            }
        }
        let commits = match &old {
            Some(old) => repo::count_commits(g, dev, &format!("{old}..{new}"))?,
            None => count_not_origin(g, dev, &new)?,
        };
        let update = [RefUpdate {
            name: target.clone(),
            old: old.clone(),
            new: Some(new.clone()),
        }];
        refs::with_locked_heads(g, &heads, &|| refs::apply(g, dev, &update, &|| Ok(())))?;
        Ok(HarvestOutcome {
            branch: r.branch.clone(),
            old: old.clone(),
            new: new.clone(),
            commits,
            uncommitted,
        })
    })();
    let _ = g.query(dev, args!["update-ref", "-d", &temp]);
    let out = result?;
    g.info(format!(
        "已收回工作区 {} 的 {} 个提交到 {}",
        r.name, out.commits, r.branch
    ));
    Ok(out)
}

pub fn remove(g: &Git, ctx: &Ctx, r: &Record, confirmed: bool) -> Result<()> {
    let (Some(name), Some(id)) = (&r.checkout, &r.checkout_id) else {
        return invalid("工作区记录缺少 ovnfs checkout 信息");
    };
    ctx.ovnfs()?.remove(g, name, id, confirmed)
}

#[cfg(test)]
mod tests {
    use super::checkout_name;

    #[test]
    fn checkout_names_are_lowercase() {
        assert_eq!(checkout_name("My Proj", "login"), "my-proj-login");
        assert_eq!(checkout_name("app", "a.b"), "app-a.b");
    }
}
