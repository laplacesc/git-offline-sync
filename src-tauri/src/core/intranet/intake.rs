//! 内网接收回传：工作仓库、接收分支、接收记录、快进与清理。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::args;
use crate::core::error::{conflict, invalid, Result, SyncError};
use crate::core::git::refs::{self, RefUpdate};
use crate::core::git::{bundle, repo, CommitInfo, Git};
use crate::core::package::{self, Kind, Manifest};
use crate::core::store::OperationLock;

const RECEIPTS: &str = "refs/offline-sync/receipts/";
const PUSHED: &str = "refs/offline-sync/pushed/";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptItem {
    /// 外网的原分支名，也是推送目标。
    pub source: String,
    /// 接收分支 `review/<seq>/<source>`。
    pub local: String,
    pub oid: String,
    pub base: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub key: String,
    pub seq: u32,
    pub file: String,
    pub received_at: u64,
    pub items: Vec<ReceiptItem>,
}

/// 工作仓库：非裸、不是镜像、不是 mirror 推送配置。
pub fn require_work_repo(g: &Git, work: &Path, mirror: &Path) -> Result<()> {
    if !repo::is_repo(g, work) {
        return invalid(format!("{} 不是 Git 仓库", work.display()));
    }
    if repo::is_bare(g, work)? {
        return invalid("工作仓库必须是普通（非裸）仓库，不能使用镜像目录");
    }
    if repo::same_dir(work, mirror) || repo::same_dir(&repo::common_dir(g, work)?, mirror) {
        return invalid("工作仓库不能与镜像目录相同");
    }
    if repo::config_get(g, work, "remote.origin.mirror").as_deref() == Some("true") {
        return invalid("工作仓库的 origin 不能是 mirror 推送配置");
    }
    Ok(())
}

/// 工作仓库不存在或为空时从 GitLab 克隆。
pub fn ensure_work_repo(g: &Git, gitlab_url: &str, work: &Path, mirror: &Path) -> Result<()> {
    if repo::can_clone_into(work) {
        if gitlab_url.trim().is_empty() {
            return invalid("未配置 GitLab 地址，无法克隆工作仓库");
        }
        g.run_nocwd(args!["clone", "--", gitlab_url.trim(), work])?;
    }
    require_work_repo(g, work, mirror)
}

fn lock(g: &Git, work: &Path) -> Result<OperationLock> {
    OperationLock::acquire(&repo::lock_target(g, work)?)
}

fn receipt_ref(key: &str) -> String {
    format!("{RECEIPTS}{key}")
}

/// 批量读取接收记录（一次 `cat-file --batch`）。
pub fn receipts(g: &Git, work: &Path) -> Result<Vec<Receipt>> {
    let entries = repo::list_refs(g, work, &[RECEIPTS.trim_end_matches('/')])?;
    if entries.is_empty() {
        return Ok(vec![]);
    }
    let input = entries.values().cloned().collect::<Vec<_>>().join("\n") + "\n";
    let out = g.query_stdin(work, args!["cat-file", "--batch"], &input)?;
    let mut rest = out.as_str();
    let mut list = Vec::with_capacity(entries.len());
    for (name, oid) in &entries {
        let broken = || SyncError::Invalid(format!("接收记录损坏：{name}"));
        let (header, body) = rest.split_once('\n').ok_or_else(broken)?;
        let size: usize = header
            .strip_prefix(&format!("{oid} blob "))
            .and_then(|s| s.parse().ok())
            .ok_or_else(broken)?;
        let json = body.get(..size).ok_or_else(broken)?;
        rest = body
            .get(size..)
            .and_then(|t| t.strip_prefix('\n'))
            .ok_or_else(broken)?;
        let r: Receipt = serde_json::from_str(json).map_err(|_| broken())?;
        if *name != receipt_ref(&r.key) || r.items.is_empty() {
            return Err(broken());
        }
        list.push(r);
    }
    list.sort_by(|a, b| b.seq.cmp(&a.seq).then(b.received_at.cmp(&a.received_at)));
    Ok(list)
}

fn find_receipt(g: &Git, work: &Path, key: &str) -> Result<Receipt> {
    receipts(g, work)?
        .into_iter()
        .find(|r| r.key == key)
        .map_or_else(|| invalid("找不到该接收记录"), Ok)
}

/// 接收分支对应的接收记录条目（推送时确定目标）。
pub fn item_for_branch(
    g: &Git,
    work: &Path,
    branch: &str,
) -> Result<Option<(Receipt, ReceiptItem)>> {
    let mut found = None;
    for r in receipts(g, work)? {
        if let Some(item) = r.items.iter().find(|i| i.local == branch).cloned() {
            if found.is_some() {
                return invalid("多个接收记录指向同一个接收分支，无法确定推送目标");
            }
            found = Some((r, item));
        }
    }
    if found.is_none() && branch.starts_with("review/") {
        return invalid("该接收分支没有接收记录，无法确定推送目标");
    }
    Ok(found)
}

#[derive(Debug, Clone, Copy, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ItemState {
    /// 接收分支待处理。
    Pending,
    /// 本地同名分支已包含接收提交。
    FastForwarded,
    /// 已推送到 GitLab。
    Pushed,
    /// 接收分支已清理。
    Cleaned,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub source: String,
    pub local: String,
    pub oid: String,
    pub base: String,
    pub state: ItemState,
    /// 接收分支仍存在（可推送、可清理）。
    pub review_exists: bool,
    pub fast_forwarded: bool,
    pub pushed: bool,
    pub commits: Vec<CommitInfo>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptView {
    pub key: String,
    pub seq: u32,
    pub file: String,
    pub received_at: u64,
    pub items: Vec<ItemView>,
}

fn pushed_ref(key: &str, source: &str) -> String {
    format!("{PUSHED}{key}/{source}")
}

fn view(g: &Git, work: &Path, r: Receipt, all: &BTreeMap<String, String>) -> ReceiptView {
    let items = r
        .items
        .iter()
        .map(|i| {
            let review_exists = all.get(&format!("refs/heads/{}", i.local)) == Some(&i.oid);
            let pushed = all.get(&pushed_ref(&r.key, &i.source)) == Some(&i.oid);
            let fast_forwarded = all
                .get(&format!("refs/heads/{}", i.source))
                .is_some_and(|local| repo::is_ancestor(g, work, &i.oid, local).unwrap_or(false));
            let state = if pushed {
                ItemState::Pushed
            } else if fast_forwarded {
                ItemState::FastForwarded
            } else if review_exists {
                ItemState::Pending
            } else {
                ItemState::Cleaned
            };
            let base = format!("refs/remotes/origin/{}", i.base);
            let commits = if repo::rev_exists(g, work, &base) {
                repo::commits_between(g, work, &base, &i.oid).unwrap_or_default()
            } else {
                vec![]
            };
            ItemView {
                source: i.source.clone(),
                local: i.local.clone(),
                oid: i.oid.clone(),
                base: i.base.clone(),
                state,
                review_exists,
                fast_forwarded,
                pushed,
                commits,
            }
        })
        .collect();
    ReceiptView {
        key: r.key,
        seq: r.seq,
        file: r.file,
        received_at: r.received_at,
        items,
    }
}

pub fn list(g: &Git, work: &Path) -> Result<Vec<ReceiptView>> {
    if !repo::is_repo(g, work) {
        return Ok(vec![]);
    }
    let all = repo::list_refs(g, work, &["refs/heads", PUSHED.trim_end_matches('/')])?;
    Ok(receipts(g, work)?
        .into_iter()
        .map(|r| view(g, work, r, &all))
        .collect())
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IntakeOutcome {
    pub receipt: ReceiptView,
    /// 该包之前已接收，本次没有任何改动。
    pub already: bool,
    pub warnings: Vec<String>,
}

pub struct IntakeSpec<'a> {
    pub project: &'a str,
    pub mainline: &'a str,
    pub gitlab_url: &'a str,
    pub work: &'a Path,
    pub mirror: &'a Path,
}

fn lacks_prerequisites(e: &SyncError) -> bool {
    matches!(e, SyncError::Git { stderr, .. } if stderr.contains("prerequisite"))
}

/// 接收一个回传包到 `review/<seq>/<分支>`。
pub fn import(g: &Git, spec: &IntakeSpec, payload: &Path) -> Result<IntakeOutcome> {
    let frozen = package::freeze(payload)?;
    let m: &Manifest = &frozen.manifest;
    if m.kind != Kind::Back {
        return invalid("这是更新包，应在外网导入");
    }
    if m.project != spec.project {
        return invalid(format!("回传包属于其他项目（{}）", m.project));
    }
    ensure_work_repo(g, spec.gitlab_url, spec.work, spec.mirror)?;
    let work = spec.work;
    let _lock = lock(g, work)?;
    let key = m.identity();
    if let Some(r) = receipts(g, work)?.into_iter().find(|r| r.key == key) {
        let all = repo::list_refs(g, work, &["refs/heads", PUSHED.trim_end_matches('/')])?;
        return Ok(IntakeOutcome {
            receipt: view(g, work, r, &all),
            already: true,
            warnings: vec![format!("回传 #{} 已接收", m.seq)],
        });
    }
    let main = format!("refs/remotes/origin/{}", spec.mainline);
    if !repo::rev_exists(g, work, &main) {
        g.run(work, args!["fetch", "--prune", "origin"])?;
    }
    if repo::repo_id(g, work, &main)? != m.repo_id {
        return invalid("回传包与工作仓库不是同一个项目（根提交不同）");
    }
    g.check_cancelled()?;

    let wanted = m.ref_map();
    if let Err(e) = bundle::unpack(g, work, &frozen.path, &wanted) {
        if !lacks_prerequisites(&e) {
            return Err(e);
        }
        g.info("工作仓库缺少回传包依赖的提交，正在从 GitLab 拉取一次");
        g.run(work, args!["fetch", "--prune", "origin"])?;
        bundle::unpack(g, work, &frozen.path, &wanted).map_err(|e| {
            if lacks_prerequisites(&e) {
                SyncError::Invalid(format!(
                    "工作仓库仍缺少回传包依赖的提交（GitLab 上也没有）。请确认外网导入的内网更新包已同步到 GitLab。\n{e}"
                ))
            } else {
                e
            }
        })?;
    }
    g.check_cancelled()?;

    let existing = repo::list_refs(g, work, &["refs/heads/review"])?;
    let prefix = if existing
        .keys()
        .any(|r| r.starts_with(&format!("refs/heads/review/{}/", m.seq)))
    {
        // 同序号的另一个包（例如外网镜像重建后序号重新开始）。
        format!("review/{}-{}", m.seq, &key[..8])
    } else {
        format!("review/{}", m.seq)
    };
    let mut items = Vec::new();
    let mut updates = Vec::new();
    for r in &m.refs {
        let source = r.name.trim_start_matches("refs/heads/").to_string();
        let out = g.exec(Some(work), &args!["merge-base", &main, &r.oid], None, false)?;
        if !out.ok() {
            return invalid(format!("回传分支 {source} 与主线没有共同历史"));
        }
        let local = format!("{prefix}/{source}");
        if !package::valid_branch(&local) {
            return invalid(format!("无法创建接收分支 {local}"));
        }
        updates.push(RefUpdate {
            name: format!("refs/heads/{local}"),
            old: None,
            new: Some(r.oid.clone()),
        });
        items.push(ReceiptItem {
            source,
            local,
            oid: r.oid.clone(),
            base: r.base.clone().unwrap_or_else(|| spec.mainline.to_string()),
        });
    }
    let receipt = Receipt {
        key: key.clone(),
        seq: m.seq,
        file: m.payload.file.clone(),
        received_at: package::now_secs(),
        items,
    };
    let blob = g
        .query_stdin(
            work,
            args!["hash-object", "-w", "--stdin"],
            &serde_json::to_string(&receipt)?,
        )?
        .trim()
        .to_string();
    updates.push(RefUpdate {
        name: receipt_ref(&key),
        old: None,
        new: Some(blob),
    });
    let max_seq = receipts(g, work)?.iter().map(|r| r.seq).max().unwrap_or(0);
    refs::apply(g, work, &updates, &|| Ok(()))?;

    let mut warnings = Vec::new();
    if max_seq > 0 && m.seq > max_seq + 1 {
        let missing: Vec<String> = (max_seq + 1..m.seq).map(|s| format!("#{s}")).collect();
        warnings.push(format!("{} 尚未接收", missing.join("、")));
    }
    g.info(format!(
        "已接收回传 #{}：{} 个分支",
        m.seq,
        receipt.items.len()
    ));
    let all = repo::list_refs(g, work, &["refs/heads", PUSHED.trim_end_matches('/')])?;
    Ok(IntakeOutcome {
        receipt: view(g, work, receipt, &all),
        already: false,
        warnings,
    })
}

/// 把本地同名分支快进到接收提交；不存在时创建。
pub fn fast_forward(g: &Git, work: &Path, key: &str, source: &str) -> Result<String> {
    let _lock = lock(g, work)?;
    let r = find_receipt(g, work, key)?;
    let item = r
        .items
        .iter()
        .find(|i| i.source == source)
        .map_or_else(|| invalid("接收记录中没有该分支"), Ok)?;
    let target = format!("refs/heads/{source}");
    let (heads, occupied) = refs::branch_heads(g, work, source)?;
    if let Some(path) = occupied {
        let dir = Path::new(&path);
        repo::ensure_worktree_clean(g, dir)?;
        if repo::current_branch(g, dir).as_deref() != Some(source) {
            return conflict(format!("{path} 正在进行其他操作，请先完成后再快进"));
        }
        if !repo::is_ancestor(g, dir, "HEAD", &item.oid)? {
            return conflict(format!(
                "本地 {source} 与接收提交已分叉，无法快进；请手动合并后推送"
            ));
        }
        g.run(
            dir,
            args!["merge", "--ff-only", "--no-autostash", &item.oid],
        )?;
        g.info(format!("已在 {path} 中把 {source} 快进到接收提交"));
        return Ok(path);
    }
    let old = repo::rev_parse(g, work, &target).ok();
    if let Some(old) = &old {
        if !repo::is_ancestor(g, work, old, &item.oid)? {
            return conflict(format!(
                "本地 {source} 与接收提交已分叉，无法快进；请手动合并后推送"
            ));
        }
    }
    let update = [RefUpdate {
        name: target,
        old,
        new: Some(item.oid.clone()),
    }];
    refs::with_locked_heads(g, &heads, &|| refs::apply(g, work, &update, &|| Ok(())))?;
    g.info(format!("已把 {source} 快进到接收提交"));
    Ok(source.to_string())
}

/// 删除一个接收记录的全部接收分支；记录保留以保证幂等。
pub fn cleanup(g: &Git, work: &Path, key: &str) -> Result<Vec<String>> {
    let _lock = lock(g, work)?;
    let r = find_receipt(g, work, key)?;
    let all = repo::list_refs(g, work, &["refs/heads/review"])?;
    let mut updates = Vec::new();
    let mut heads = Vec::new();
    for i in &r.items {
        let name = format!("refs/heads/{}", i.local);
        let Some(oid) = all.get(&name) else { continue };
        for head in refs::unoccupied_heads(g, work, &i.local)? {
            if !heads.contains(&head) {
                heads.push(head);
            }
        }
        updates.push(RefUpdate {
            name,
            old: Some(oid.clone()),
            new: None,
        });
    }
    if updates.is_empty() {
        return Ok(vec![]);
    }
    refs::with_locked_heads(g, &heads, &|| refs::apply(g, work, &updates, &|| Ok(())))?;
    let removed: Vec<String> = updates
        .iter()
        .map(|u| u.name.trim_start_matches("refs/heads/").to_string())
        .collect();
    g.info(format!("已清理 {} 个接收分支", removed.len()));
    Ok(removed)
}

/// 推送成功后记录。
pub fn mark_pushed(g: &Git, work: &Path, key: &str, source: &str, oid: &str) -> Result<()> {
    g.query(work, args!["update-ref", pushed_ref(key, source), oid])?;
    Ok(())
}
