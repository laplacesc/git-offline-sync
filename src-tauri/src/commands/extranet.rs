//! 外网命令：导入更新包、同步开发仓库、导出回传。

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

use super::{extranet_side, mutate, ovnfs, project, query, transfer_file, CmdResult};
use crate::core::activity::{kind_label, ActivityDetail, Fact, Summarize};
use crate::core::config::{ExtranetSide, Project};
use crate::core::error::Result;
use crate::core::extranet::dev_repo::{self, DevRepoStatus, Identity};
use crate::core::extranet::mirror_import::{
    self, ImportConfirmation, ImportOutcome, ImportPreview, MirrorInfo, QueueItem,
};
use crate::core::extranet::return_export::{self, ReturnBranch, ReturnExport, ReturnSpec};
use crate::core::git::Git;
use crate::core::package::{self, Kind, PackageEntry};

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtranetOverview {
    pub mirror: MirrorInfo,
    pub dev: DevRepoStatus,
    /// 待导入队列（含已导入、缺号、需确认、无法导入的包）。
    pub queue: Vec<QueueItem>,
    /// 已导出的回传包，新的在前。
    pub returns: Vec<PackageEntry>,
}

#[tauri::command]
#[specta::specta]
pub async fn extranet_overview(app: AppHandle, project_id: String) -> CmdResult<ExtranetOverview> {
    let p = project(&app, &project_id)?;
    let side = extranet_side(&p)?.clone();
    query(app, move |g| {
        let mirror = PathBuf::from(&p.mirror_dir);
        let transfer = PathBuf::from(&p.transfer_dir);
        let mut returns: Vec<PackageEntry> = package::list(&transfer)?
            .into_iter()
            .filter(|e| {
                e.manifest
                    .as_ref()
                    .is_some_and(|m| m.kind == Kind::Back && m.project == p.package_name)
            })
            .collect();
        returns.sort_by_key(|e| std::cmp::Reverse(e.manifest.as_ref().map_or(0, |m| m.seq)));
        Ok(ExtranetOverview {
            mirror: mirror_import::mirror_info(g, &mirror)?,
            dev: dev_repo::status(g, &PathBuf::from(&side.dev_repo), &mirror),
            queue: mirror_import::queue(g, &mirror, &transfer, &p.package_name)?,
            returns,
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn preview_import(
    app: AppHandle,
    project_id: String,
    file: String,
) -> CmdResult<ImportPreview> {
    let p = project(&app, &project_id)?;
    extranet_side(&p)?;
    let payload = transfer_file(&p, &file)?;
    query(app, move |g| {
        mirror_import::preview(g, &PathBuf::from(&p.mirror_dir), &payload, &p.package_name)
    })
    .await
}

fn sync_dev(g: &Git, p: &Project, side: &ExtranetSide) -> Result<()> {
    dev_repo::sync(
        g,
        &PathBuf::from(&side.dev_repo),
        &PathBuf::from(&p.mirror_dir),
        &Identity {
            name: &side.user_name,
            email: &side.user_email,
        },
    )
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub outcome: ImportOutcome,
    /// 导入成功后同步开发仓库失败的原因；镜像已更新，可单独重试。
    pub dev_sync_error: Option<String>,
}

impl Summarize for ImportResult {
    fn detail(&self) -> Option<ActivityDetail> {
        let o = &self.outcome;
        let mut facts = vec![Fact {
            label: "文件".into(),
            value: o.file.clone(),
        }];
        if let Some(e) = &self.dev_sync_error {
            facts.push(Fact {
                label: "开发仓库同步失败".into(),
                value: e.clone(),
            });
        }
        Some(ActivityDetail {
            summary: format!(
                "#{} · {} · 新增 {} 更新 {} 删除 {}",
                o.seq,
                kind_label(o.kind),
                o.added,
                o.updated,
                o.deleted
            ),
            facts,
        })
    }
}

#[tauri::command]
#[specta::specta]
pub async fn import_package(
    app: AppHandle,
    project_id: String,
    file: String,
    confirmation: Option<ImportConfirmation>,
) -> CmdResult<ImportResult> {
    let p = project(&app, &project_id)?;
    let side = extranet_side(&p)?.clone();
    let payload = transfer_file(&p, &file)?;
    mutate(app, &project_id, "导入更新包", move |g| {
        let outcome = mirror_import::import(
            g,
            &PathBuf::from(&p.mirror_dir),
            &payload,
            &p.package_name,
            confirmation.as_ref(),
        )?;
        g.check_cancelled()?;
        let dev_sync_error = sync_dev(g, &p, &side).err().map(|e| e.to_string());
        Ok(ImportResult {
            outcome,
            dev_sync_error,
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn sync_dev_repo(app: AppHandle, project_id: String) -> CmdResult<DevRepoStatus> {
    let p = project(&app, &project_id)?;
    let side = extranet_side(&p)?.clone();
    mutate(app, &project_id, "同步开发仓库", move |g| {
        sync_dev(g, &p, &side)?;
        Ok(dev_repo::status(
            g,
            &PathBuf::from(&side.dev_repo),
            &PathBuf::from(&p.mirror_dir),
        ))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn return_branches(
    app: AppHandle,
    project_id: String,
    all: bool,
) -> CmdResult<Vec<ReturnBranch>> {
    let p = project(&app, &project_id)?;
    let dev = PathBuf::from(&extranet_side(&p)?.dev_repo);
    let handle = app.clone();
    query(app, move |g| {
        let tool = ovnfs(&handle, false).1;
        return_export::branches(g, &dev, &p.mainline, tool.as_ref(), all)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn export_return(
    app: AppHandle,
    project_id: String,
    branches: Vec<String>,
) -> CmdResult<ReturnExport> {
    let p = project(&app, &project_id)?;
    let dev = PathBuf::from(&extranet_side(&p)?.dev_repo);
    mutate(app, &project_id, "导出回传包", move |g| {
        return_export::export(
            g,
            &ReturnSpec {
                project: &p.package_name,
                mirror: &PathBuf::from(&p.mirror_dir),
                dev: &dev,
                transfer: &PathBuf::from(&p.transfer_dir),
                branches: &branches,
            },
        )
    })
    .await
}
