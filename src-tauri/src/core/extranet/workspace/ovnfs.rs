//! ovnfs 后端：写时复制的 checkout，拥有独立的 git 引用副本。
//!
//! 只使用 `new` / `ls` / `rm`；提交通过 `git fetch` 收回，从不使用 `ovnfs land/apply`。

use std::path::{Path, PathBuf};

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

/// 收回、刷新与未收回统计的对象：应用创建的 ovnfs 工作区或外部 checkout。
#[derive(Debug, Clone)]
pub struct Target {
    /// 工作区名称或外部 checkout 的 ovnfs 名称。
    pub name: String,
    pub external: bool,
    pub dir: PathBuf,
    /// 收回的分支：checkout 当前检出的分支（分离 HEAD 时为空）。
    pub branch: Option<String>,
    /// 工作区记录的分支；外部 checkout 为空。与 `branch` 不同说明在 checkout 中改过名。
    pub recorded_branch: Option<String>,
    /// ovnfs checkout ID，用于临时引用名。
    pub id: String,
}

impl Target {
    pub fn recorded(g: &Git, r: &Record) -> Self {
        let dir = PathBuf::from(&r.path);
        Target {
            name: r.name.clone(),
            external: false,
            branch: repo::current_branch(g, &dir),
            recorded_branch: Some(r.branch.clone()),
            dir,
            id: r.checkout_id.clone().unwrap_or_else(|| r.name.clone()),
        }
    }

    pub fn external(g: &Git, c: &Checkout) -> Self {
        let dir = PathBuf::from(&c.path);
        Target {
            name: c.name.clone(),
            external: true,
            branch: repo::current_branch(g, &dir),
            recorded_branch: None,
            dir,
            id: c.id.clone(),
        }
    }

    fn label(&self) -> String {
        if self.external {
            format!("外部 checkout {}", self.name)
        } else {
            format!("工作区 {}", self.name)
        }
    }

    fn existing_dir(&self) -> Result<&Path> {
        if self.dir.is_dir() {
            Ok(&self.dir)
        } else {
            invalid(format!("{} 的目录已不存在", self.label()))
        }
    }
}

/// 让 checkout 中的 `origin/*` 和标签与开发仓库一致；不动分支、暂存区和文件。
pub fn refresh(g: &Git, dev: &Path, t: &Target) -> Result<()> {
    let dir = t.existing_dir()?;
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
    g.info(format!("已刷新{}的基线", t.label()));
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

/// (尚未收回的提交数, 开发仓库分支是否有工作区没有的提交)；没有分支时为 `None`。
pub fn unharvested(g: &Git, dev: &Path, t: &Target) -> Result<Option<(u32, bool)>> {
    let Some(branch) = &t.branch else {
        return Ok(None);
    };
    let dir = t.dir.as_path();
    let Some(head) = repo::resolve(g, dir, &format!("refs/heads/{branch}")) else {
        return Ok(Some((0, false)));
    };
    Ok(Some(
        match repo::resolve(g, dev, &format!("refs/heads/{branch}")) {
            Some(d) if d == head => (0, false),
            Some(d) if repo::rev_exists(g, dir, &d) => (
                repo::count_commits(g, dir, &format!("{d}..{head}"))?,
                !repo::is_ancestor(g, dir, &d, &head)?,
            ),
            // 开发仓库分支的提交不在工作区里：已分叉。
            Some(_) => (count_not_origin(g, dir, &head)?, true),
            None => (count_not_origin(g, dir, &head)?, false),
        },
    ))
}

/// 工作区在 checkout 中改名后，收回时一并删除的开发仓库旧分支及其当时的提交。
pub struct Retire {
    pub branch: String,
    pub oid: String,
}

/// 旧分支可以删除时返回 CAS 删除，否则返回保留原因。
fn retire_update(
    g: &Git,
    dev: &Path,
    r: &Retire,
    new: &str,
) -> Result<std::result::Result<RefUpdate, String>> {
    if !repo::is_ancestor(g, dev, &r.oid, new)? {
        return Ok(Err(format!("{} 有新分支中没有的提交", r.branch)));
    }
    if let Some(path) = refs::branch_heads(g, dev, &r.branch)?.1 {
        return Ok(Err(format!("{} 正被工作树使用（{path}）", r.branch)));
    }
    Ok(Ok(RefUpdate {
        name: format!("refs/heads/{}", r.branch),
        old: Some(r.oid.clone()),
        new: None,
    }))
}

pub fn harvest(g: &Git, dev: &Path, t: &Target, retire: Option<&Retire>) -> Result<HarvestOutcome> {
    let dir = t.existing_dir()?;
    let Some(branch) = &t.branch else {
        return conflict(format!(
            "{} 未检出分支，请先在 checkout 中切换到分支再收回",
            t.label()
        ));
    };
    let uncommitted = repo::worktree_changes(g, dir)?.len() as u32;
    let new = repo::rev_parse(g, dir, &format!("refs/heads/{branch}"))?;
    let target = format!("refs/heads/{branch}");
    let heads = refs::unoccupied_heads(g, dev, branch)?;
    let old = repo::resolve(g, dev, &target);
    // 开发仓库已与 checkout 相同时无需 fetch，但仍要处理旧分支（补上上次未完成的清理）。
    let fetch = old.as_deref() != Some(new.as_str());
    // 先取到私有引用，核对后再用 CAS 更新分支。
    let temp = format!("refs/offline-sync/harvest/{}", t.id);
    if fetch {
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
    }
    let result = (|| -> Result<HarvestOutcome> {
        let mut update = Vec::new();
        let mut commits = 0;
        if fetch {
            if repo::rev_parse(g, dev, &temp)? != new {
                return conflict("工作区分支在收回过程中发生变化，请重试");
            }
            if let Some(old) = &old {
                if !repo::is_ancestor(g, dev, old, &new)? {
                    return conflict(format!(
                        "开发仓库的 {branch} 有工作区中没有的提交，已拒绝收回；请先在工作区中整合这些提交"
                    ));
                }
            }
            commits = match &old {
                Some(old) => repo::count_commits(g, dev, &format!("{old}..{new}"))?,
                None => count_not_origin(g, dev, &new)?,
            };
            update.push(RefUpdate {
                name: target.clone(),
                old: old.clone(),
                new: Some(new.clone()),
            });
        }
        let (mut retired, mut kept_reason) = (None, None);
        if let Some(r) = retire {
            match retire_update(g, dev, r, &new)? {
                Ok(u) => {
                    update.push(u);
                    retired = Some(r.branch.clone());
                }
                Err(why) => kept_reason = Some(why),
            }
        }
        if !update.is_empty() {
            // 新分支更新与旧分支删除在同一事务中，要么都成功，要么都不变。
            refs::with_locked_heads(g, &heads, &|| refs::apply(g, dev, &update, &|| Ok(())))?;
        }
        Ok(HarvestOutcome {
            branch: branch.clone(),
            old: old.clone(),
            new: new.clone(),
            commits,
            uncommitted,
            retired,
            kept_reason,
        })
    })();
    if fetch {
        let _ = g.query(dev, args!["update-ref", "-d", &temp]);
    }
    let out = result?;
    g.info(format!(
        "已收回{} 的 {} 个提交到 {branch}",
        t.label(),
        out.commits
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
