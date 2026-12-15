//! 推送确认：冻结推送计划、执行前重校验、显式 lease、核实结果。

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    LazyLock, Mutex,
};

use serde::Serialize;
use specta::Type;

use super::intake::{self, require_work_repo};
use crate::args;
use crate::core::error::{conflict, invalid, stale, Result, SyncError};
use crate::core::extranet::dev_repo::PUSH_DISABLED;
use crate::core::extranet::mirror_import::is_ext_mirror;
use crate::core::git::{redact, repo, CommitInfo, Git};
use crate::core::package::{valid_branch, valid_oid};
use crate::core::store::OperationLock;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PushPlan {
    pub plan_id: String,
    pub branch: String,
    pub source_oid: String,
    pub target_ref: String,
    pub remote_url: String,
    pub remote_oid: Option<String>,
    pub commits: Vec<CommitInfo>,
    pub non_fast_forward: bool,
}

struct StoredPlan {
    plan: PushPlan,
    work: PathBuf,
    url: String,
    configuration: String,
    receipt: Option<(String, String)>,
}

static PLANS: LazyLock<Mutex<HashMap<String, StoredPlan>>> = LazyLock::new(Default::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

fn plans() -> std::sync::MutexGuard<'static, HashMap<String, StoredPlan>> {
    PLANS.lock().unwrap_or_else(|e| e.into_inner())
}

/// origin 唯一推送地址与影响推送的配置快照。
fn remote_configuration(g: &Git, work: &Path, mirror: &Path) -> Result<(String, String)> {
    require_work_repo(g, work, mirror)?;
    if !repo::config_get_all(g, work, "remote.origin.push").is_empty() {
        return invalid("origin 配置了 push refspec，请清除后再推送");
    }
    let fetch = g.query(work, args!["remote", "get-url", "--all", "origin"])?;
    let push = g.query(
        work,
        args!["remote", "get-url", "--push", "--all", "origin"],
    )?;
    if fetch.lines().count() != 1 || push.lines().count() != 1 {
        return invalid("origin 必须只有一个拉取地址和一个推送地址");
    }
    let url = push.trim().to_string();
    if url.is_empty() || url.starts_with('-') || url == PUSH_DISABLED {
        return invalid("该远程地址禁止推送");
    }
    let local = PathBuf::from(url.strip_prefix("file://").unwrap_or(&url));
    let local = if local.is_absolute() {
        local
    } else {
        work.join(local)
    };
    if local.exists() && (repo::same_dir(&local, mirror) || is_ext_mirror(g, &local)) {
        return invalid("禁止向镜像仓库推送");
    }
    let configuration = g
        .exec(
            Some(work),
            &args![
                "config",
                "--null",
                "--get-regexp",
                r"^(remote\.origin\.|push\.|url\.)"
            ],
            None,
            false,
        )?
        .stdout;
    Ok((url, configuration))
}

/// 一次性的临时 remote：地址只解析一次，不写入仓库配置。
struct FrozenRemote {
    name: String,
    config: Vec<OsString>,
    _file: tempfile::NamedTempFile,
}

impl FrozenRemote {
    fn new(g: &Git, work: &Path, url: &str) -> Result<Self> {
        let name = format!(
            "offline-sync-frozen-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        if !repo::config_get_all(g, work, &format!("remote.{name}.url")).is_empty() {
            return invalid("临时推送 remote 名称已被占用");
        }
        let alias = format!("{name}:");
        let file = tempfile::NamedTempFile::new()?;
        fs::write(
            file.path(),
            format!("[remote \"{name}\"]\nurl = {alias}\npushurl = {alias}\n"),
        )?;
        // URL 可能含 '='，不能放进 `-c key=value`。
        g.query(
            work,
            args![
                "config",
                "--file",
                file.path(),
                "--add",
                format!("url.{url}.insteadOf"),
                &alias
            ],
        )?;
        let remote = Self {
            config: args!["-c", format!("include.path={}", file.path().display())],
            name,
            _file: file,
        };
        let resolved = g.query(work, remote.command(args!["remote", "-v"]))?;
        let prefix = format!("{}\t", remote.name);
        let addresses: Vec<_> = resolved
            .lines()
            .filter(|l| l.starts_with(&prefix))
            .collect();
        if addresses
            != [
                format!("{prefix}{url} (fetch)"),
                format!("{prefix}{url} (push)"),
            ]
        {
            return invalid("临时 remote 地址与已确认地址不一致，请检查 URL 重写配置");
        }
        Ok(remote)
    }

    fn command(&self, command: Vec<OsString>) -> Vec<OsString> {
        let mut a = self.config.clone();
        a.extend(command);
        a
    }

    fn oid(&self, g: &Git, work: &Path, target: &str) -> Result<Option<String>> {
        let out = g.query(
            work,
            self.command(args!["ls-remote", "--refs", "--", &self.name, target]),
        )?;
        let mut found = None;
        for line in out.lines() {
            let mut parts = line.split_whitespace();
            let oid = parts.next().unwrap_or_default();
            if parts.next() != Some(target) || !valid_oid(oid) || found.is_some() {
                return invalid("远程返回了不明确的目标引用");
            }
            found = Some(oid.to_string());
        }
        Ok(found)
    }
}

/// 准备推送：冻结计划。`branch` 为本地分支名（含接收分支）。
pub fn prepare(
    g: &Git,
    work: &Path,
    mirror: &Path,
    branch: &str,
    mainline: &str,
) -> Result<PushPlan> {
    let work = std::path::absolute(work)?;
    let _lock = OperationLock::acquire(&repo::lock_target(g, &work)?)?;
    let (url, configuration) = remote_configuration(g, &work, mirror)?;
    if !valid_branch(branch) {
        return invalid("推送分支名无效");
    }
    let receipt = intake::item_for_branch(g, &work, branch)?;
    let target = receipt.as_ref().map_or(branch, |(_, i)| i.source.as_str());
    let target_ref = format!("refs/heads/{target}");
    let source_oid = repo::rev_parse(g, &work, &format!("refs/heads/{branch}"))?;
    let remote = FrozenRemote::new(g, &work, &url)?;
    let old = remote.oid(g, &work, &target_ref)?;
    if let Some(oid) = &old {
        if !repo::rev_exists(g, &work, oid) {
            g.run(
                &work,
                remote.command(args![
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    &remote.name,
                    &target_ref
                ]),
            )?;
            if remote.oid(g, &work, &target_ref)?.as_ref() != Some(oid) {
                return stale("远程分支已变化，请重新检查");
            }
        }
    }
    let base = match &old {
        Some(oid) => oid.clone(),
        None => {
            let base = receipt
                .as_ref()
                .map(|(_, i)| i.base.clone())
                .unwrap_or_else(|| mainline.to_string());
            repo::rev_parse(g, &work, &format!("refs/remotes/origin/{base}")).or_else(|_| {
                repo::rev_parse(g, &work, &format!("refs/remotes/origin/{mainline}"))
            })?
        }
    };
    let non_fast_forward = match &old {
        Some(oid) => !repo::is_ancestor(g, &work, oid, &source_oid)?,
        None => false,
    };
    if old.as_deref() == Some(source_oid.as_str()) {
        return conflict(format!("GitLab 上的 {target} 已是该提交，无需推送"));
    }
    let plan = PushPlan {
        plan_id: format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ),
        branch: branch.to_string(),
        commits: repo::commits_between(g, &work, &base, &source_oid)?,
        source_oid,
        target_ref,
        remote_url: redact(&url),
        remote_oid: old,
        non_fast_forward,
    };
    plans().insert(
        plan.plan_id.clone(),
        StoredPlan {
            plan: plan.clone(),
            work,
            url,
            configuration,
            receipt: receipt.map(|(r, i)| (r.key, i.source)),
        },
    );
    Ok(plan)
}

/// 放弃未执行的计划。
pub fn discard(plan_id: &str) {
    plans().remove(plan_id);
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "result"
)]
pub enum PushOutcome {
    /// 远程目标已核实等于源提交。`from` 为推送前的远程值（新建分支时为空）。
    Pushed {
        target: String,
        branch: String,
        from: Option<String>,
        to: String,
        commits: u32,
    },
    /// 无法确认：远程当前值与 Git 输出。
    Unknown {
        branch: String,
        remote_oid: Option<String>,
        detail: String,
    },
}

/// 执行计划。`force` 是用户对非快进的明确确认。
pub fn execute(g: &Git, mirror: &Path, plan_id: &str, force: bool) -> Result<PushOutcome> {
    let stored = plans()
        .remove(plan_id)
        .ok_or_else(|| SyncError::Stale("推送计划已失效，请重新检查".into()))?;
    let plan = &stored.plan;
    let work = &stored.work;
    if plan.non_fast_forward && !force {
        return invalid("目标不是快进更新，需要明确确认覆盖远程（force-with-lease）");
    }
    let _lock = OperationLock::acquire(&repo::lock_target(g, work)?)?;
    let (url, configuration) = remote_configuration(g, work, mirror)?;
    if url != stored.url
        || configuration != stored.configuration
        || repo::rev_parse(g, work, &format!("refs/heads/{}", plan.branch))? != plan.source_oid
    {
        return stale("计划已过期：提交或远程配置已变化，请重新检查");
    }
    let remote = FrozenRemote::new(g, work, &url)?;
    if remote.oid(g, work, &plan.target_ref)? != plan.remote_oid {
        return stale("计划已过期：远程目标已变化，请重新检查");
    }
    g.check_cancelled()?;
    let mut command = args![
        "-c",
        "push.followTags=false",
        "push",
        "--no-follow-tags",
        "--recurse-submodules=no"
    ];
    // 快进推送也带 lease：计划后被删除或移动的远程引用不会被重建或覆盖。
    command.push(
        format!(
            "--force-with-lease={}:{}",
            plan.target_ref,
            plan.remote_oid.as_deref().unwrap_or("")
        )
        .into(),
    );
    command.extend(args![
        "--",
        &remote.name,
        format!("{}:{}", plan.source_oid, plan.target_ref)
    ]);
    let pushed = g.exec(Some(work), &remote.command(command), None, true);
    // 取消或超时后服务器可能已接受；用独立的有界超时核实实际结果。
    let verify = g.verification();
    let detail = |extra: String| match &pushed {
        Ok(out) => redact(out.stderr.trim()),
        Err(e) => redact(&e.to_string()),
    } + &extra;
    match remote.oid(&verify, work, &plan.target_ref) {
        Ok(Some(oid)) if oid == plan.source_oid => {
            if let Some((key, source)) = &stored.receipt {
                intake::mark_pushed(&verify, work, key, source, &oid)?;
            }
            g.info(format!("已核实推送 {}", plan.target_ref));
            Ok(PushOutcome::Pushed {
                target: plan.target_ref.clone(),
                branch: plan.branch.clone(),
                from: plan.remote_oid.clone(),
                to: oid,
                commits: plan.commits.len() as u32,
            })
        }
        Ok(actual) => Ok(PushOutcome::Unknown {
            branch: plan.branch.clone(),
            remote_oid: actual,
            detail: detail(String::new()),
        }),
        Err(e) => Ok(PushOutcome::Unknown {
            branch: plan.branch.clone(),
            remote_oid: None,
            detail: detail(format!(
                "\n无法核验远程目标，推送可能已经生效：{}",
                redact(&e.to_string())
            )),
        }),
    }
}
