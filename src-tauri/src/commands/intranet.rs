//! 内网命令：镜像、导出更新包、接收回传、快进、清理与推送。

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

use super::{intranet_side, mutate, project, query, transfer_file, CmdResult};
use crate::core::intranet::export::{self, ExportOutcome, ExportSpec, MirrorStatus};
use crate::core::intranet::intake::{self, IntakeOutcome, IntakeSpec, ReceiptView};
use crate::core::intranet::push::{self, PushOutcome, PushPlan};
use crate::core::package::{self, Kind, PackageEntry};

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IntranetOverview {
    pub mirror: MirrorStatus,
    /// 本项目已导出的更新包（新的在前）。
    pub exports: Vec<PackageEntry>,
}

fn project_packages(
    transfer: &str,
    name: &str,
    back: bool,
) -> crate::core::error::Result<Vec<PackageEntry>> {
    let mut list: Vec<PackageEntry> = package::list(&PathBuf::from(transfer))?
        .into_iter()
        .filter(|e| match &e.manifest {
            Some(m) => m.project == name && (m.kind == Kind::Back) == back,
            None => back,
        })
        .collect();
    list.sort_by_key(|e| {
        std::cmp::Reverse(e.manifest.as_ref().map_or(e.modified, |m| m.created_at))
    });
    Ok(list)
}

#[tauri::command]
#[specta::specta]
pub async fn intranet_overview(app: AppHandle, project_id: String) -> CmdResult<IntranetOverview> {
    let p = project(&app, &project_id)?;
    intranet_side(&p)?;
    query(app, move |g| {
        Ok(IntranetOverview {
            mirror: export::status(g, &PathBuf::from(&p.mirror_dir))?,
            exports: project_packages(&p.transfer_dir, &p.package_name, false)?,
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_mirror(app: AppHandle, project_id: String) -> CmdResult<MirrorStatus> {
    let p = project(&app, &project_id)?;
    let url = intranet_side(&p)?.gitlab_url.clone();
    mutate(app, &project_id, "创建内网镜像", move |g| {
        export::create_mirror(g, &url, &PathBuf::from(&p.mirror_dir))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn fetch_mirror(app: AppHandle, project_id: String) -> CmdResult<MirrorStatus> {
    let p = project(&app, &project_id)?;
    intranet_side(&p)?;
    mutate(app, &project_id, "从 GitLab 拉取", move |g| {
        let mirror = PathBuf::from(&p.mirror_dir);
        export::fetch(g, &mirror)?;
        export::status(g, &mirror)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn export_package(
    app: AppHandle,
    project_id: String,
    fetch: bool,
    force_full: bool,
) -> CmdResult<ExportOutcome> {
    let p = project(&app, &project_id)?;
    intranet_side(&p)?;
    mutate(app, &project_id, "导出更新包", move |g| {
        export::export(
            g,
            &ExportSpec {
                project: &p.package_name,
                mainline: &p.mainline,
                mirror: &PathBuf::from(&p.mirror_dir),
                transfer: &PathBuf::from(&p.transfer_dir),
                fetch,
                force_full,
            },
        )
    })
    .await
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IntranetReturns {
    /// 传输目录中的回传包（含无法识别的包）。
    pub packages: Vec<PackageEntry>,
    /// 已接收的回传，序号新的在前。
    pub receipts: Vec<ReceiptView>,
}

#[tauri::command]
#[specta::specta]
pub async fn intranet_returns(app: AppHandle, project_id: String) -> CmdResult<IntranetReturns> {
    let p = project(&app, &project_id)?;
    let work = PathBuf::from(&intranet_side(&p)?.work_dir);
    query(app, move |g| {
        Ok(IntranetReturns {
            packages: project_packages(&p.transfer_dir, &p.package_name, true)?,
            receipts: intake::list(g, &work)?,
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn intake_return(
    app: AppHandle,
    project_id: String,
    file: String,
) -> CmdResult<IntakeOutcome> {
    let p = project(&app, &project_id)?;
    let side = intranet_side(&p)?.clone();
    let payload = transfer_file(&p, &file)?;
    mutate(app, &project_id, "接收回传", move |g| {
        intake::import(
            g,
            &IntakeSpec {
                project: &p.package_name,
                mainline: &p.mainline,
                gitlab_url: &side.gitlab_url,
                work: &PathBuf::from(&side.work_dir),
                mirror: &PathBuf::from(&p.mirror_dir),
            },
            &payload,
        )
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn fast_forward_return(
    app: AppHandle,
    project_id: String,
    key: String,
    branch: String,
) -> CmdResult<String> {
    let p = project(&app, &project_id)?;
    let work = PathBuf::from(&intranet_side(&p)?.work_dir);
    mutate(app, &project_id, "快进本地分支", move |g| {
        intake::fast_forward(g, &work, &key, &branch)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn cleanup_return(
    app: AppHandle,
    project_id: String,
    key: String,
) -> CmdResult<Vec<String>> {
    let p = project(&app, &project_id)?;
    let work = PathBuf::from(&intranet_side(&p)?.work_dir);
    mutate(app, &project_id, "清理接收分支", move |g| {
        intake::cleanup(g, &work, &key)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn prepare_push(
    app: AppHandle,
    project_id: String,
    branch: String,
) -> CmdResult<PushPlan> {
    let p = project(&app, &project_id)?;
    let work = PathBuf::from(&intranet_side(&p)?.work_dir);
    mutate(app, &project_id, "检查推送", move |g| {
        push::prepare(
            g,
            &work,
            &PathBuf::from(&p.mirror_dir),
            &branch,
            &p.mainline,
        )
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn execute_push(
    app: AppHandle,
    project_id: String,
    plan_id: String,
    force: bool,
) -> CmdResult<PushOutcome> {
    let p = project(&app, &project_id)?;
    intranet_side(&p)?;
    mutate(app, &project_id, "推送到 GitLab", move |g| {
        push::execute(g, &PathBuf::from(&p.mirror_dir), &plan_id, force)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub fn discard_push(plan_id: String) {
    push::discard(&plan_id);
}
