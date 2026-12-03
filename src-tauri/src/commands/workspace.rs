//! 工作区命令（外网开发仓库上的 worktree / ovnfs 工作区）。

use std::path::PathBuf;

use tauri::AppHandle;

use super::{extranet_side, mutate, ovnfs, project, query, CmdResult};
use crate::core::config::Project;
use crate::core::error::Result;
use crate::core::extranet::workspace::{
    self, CreateWorkspace, Ctx, HarvestOutcome, WorkspaceRef, WorkspaceStatus,
};
use crate::core::git::Git;
use crate::core::ovnfs::Ovnfs;

fn with_ctx<T>(p: &Project, tool: Option<&Ovnfs>, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
    let crate::core::config::Side::Extranet(side) = &p.side else {
        unreachable!("checked by extranet_side")
    };
    let dev = PathBuf::from(&side.dev_repo);
    let root = PathBuf::from(&side.workspace_root);
    f(&Ctx {
        dev: &dev,
        root: &root,
        project: &p.package_name,
        mainline: &p.mainline,
        ovnfs: tool,
    })
}

async fn run<T, F>(app: AppHandle, project_id: String, label: Option<&str>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Git, &Ctx) -> Result<T> + Send + 'static,
{
    let p = project(&app, &project_id)?;
    extranet_side(&p)?;
    let tool = ovnfs(&app, false).1;
    let body = move |g: &Git| with_ctx(&p, tool.as_ref(), |ctx| f(g, ctx));
    match label {
        Some(label) => mutate(app, label, body).await,
        None => query(app, body).await,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_workspaces(
    app: AppHandle,
    project_id: String,
) -> CmdResult<Vec<WorkspaceStatus>> {
    run(app, project_id, None, workspace::list).await
}

/// 新建工作区时可选的分支：镜像分支（作为基准）与开发仓库的本地分支。
#[derive(serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BranchOptions {
    pub remote: Vec<String>,
    pub local: Vec<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn branch_options(app: AppHandle, project_id: String) -> CmdResult<BranchOptions> {
    run(app, project_id, None, |g, ctx| {
        if !crate::core::git::repo::is_repo(g, ctx.dev) {
            return Ok(BranchOptions {
                remote: vec![],
                local: vec![],
            });
        }
        let names = |prefix: &str| -> Result<Vec<String>> {
            let refs = crate::core::git::repo::list_refs(g, ctx.dev, &[prefix])?;
            Ok(refs
                .into_keys()
                .filter_map(|r| r.strip_prefix(&format!("{prefix}/")).map(str::to_owned))
                .filter(|b| b != "HEAD")
                .collect())
        };
        Ok(BranchOptions {
            remote: names("refs/remotes/origin")?,
            local: names("refs/heads")?,
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_workspace(
    app: AppHandle,
    project_id: String,
    request: CreateWorkspace,
) -> CmdResult<WorkspaceStatus> {
    run(app, project_id, Some("新建工作区"), move |g, ctx| {
        workspace::create(g, ctx, &request)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn refresh_workspace(
    app: AppHandle,
    project_id: String,
    target: WorkspaceRef,
) -> CmdResult<()> {
    run(app, project_id, Some("刷新工作区"), move |g, ctx| {
        workspace::refresh(g, ctx, &target)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn harvest_workspace(
    app: AppHandle,
    project_id: String,
    target: WorkspaceRef,
    expected_branch: Option<String>,
) -> CmdResult<HarvestOutcome> {
    run(app, project_id, Some("收回提交"), move |g, ctx| {
        workspace::harvest(g, ctx, &target, expected_branch.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_workspace(
    app: AppHandle,
    project_id: String,
    target: WorkspaceRef,
    confirmed: bool,
) -> CmdResult<()> {
    run(app, project_id, Some("删除工作区"), move |g, ctx| {
        workspace::remove(g, ctx, &target, confirmed)
    })
    .await
}
