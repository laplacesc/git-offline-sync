//! v3 应用配置：多项目，内网/外网角色各自的目录与参数。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::error::{invalid, Result};
use super::package::{valid_branch, valid_project};
use super::store;
use super::terminal::{self, Terminal};

pub const FILE: &str = "config.v3.json";
/// v2 配置文件名：只用于提示，不读取。
const LEGACY_FILE: &str = "config.json";

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntranetSide {
    /// GitLab 仓库地址（克隆镜像与工作仓库、推送）。
    pub gitlab_url: String,
    /// 接收回传与推送用的普通工作仓库。
    pub work_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtranetSide {
    /// 唯一的开发仓库（从外网镜像克隆）。
    pub dev_repo: String,
    pub user_name: String,
    pub user_email: String,
    /// 工作区（worktree）存放目录。
    pub workspace_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "role", rename_all = "camelCase")]
pub enum Side {
    Intranet(IntranetSide),
    Extranet(ExtranetSide),
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Project {
    pub id: String,
    /// 显示名。
    pub name: String,
    /// 包名前缀，也是清单中的 project，两端必须一致。
    pub package_name: String,
    pub mainline: String,
    pub transfer_dir: String,
    pub mirror_dir: String,
    pub side: Side,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppConfig {
    pub projects: Vec<Project>,
    pub active_project: Option<String>,
    pub git_path: Option<String>,
    pub ovnfs_path: Option<String>,
    pub theme: Theme,
    /// “在终端中打开”使用的终端；系统默认时不写入文件。
    #[serde(default, skip_serializing_if = "Terminal::is_system")]
    pub terminal: Terminal,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoadedConfig {
    pub config: AppConfig,
    pub path: String,
    /// 发现 v2 配置且尚无 v3 配置：界面提示一次需要重新配置。
    pub legacy_detected: bool,
}

pub fn load(dir: &Path) -> Result<LoadedConfig> {
    let path = dir.join(FILE);
    let config = store::read_json_opt::<AppConfig>(&path)?;
    let legacy_detected = config.is_none() && dir.join(LEGACY_FILE).is_file();
    Ok(LoadedConfig {
        config: config.unwrap_or_default(),
        path: path.display().to_string(),
        legacy_detected,
    })
}

pub fn save(dir: &Path, config: &AppConfig) -> Result<()> {
    validate(config)?;
    store::write_json(&dir.join(FILE), config)
}

pub fn project<'a>(config: &'a AppConfig, id: &str) -> Result<&'a Project> {
    config
        .projects
        .iter()
        .find(|p| p.id == id)
        .map_or_else(|| invalid("项目不存在，请刷新后重试"), Ok)
}

fn normalized(p: &str) -> PathBuf {
    let path = PathBuf::from(p.trim());
    path.canonicalize()
        .unwrap_or_else(|_| path.components().collect::<PathBuf>())
}

fn require_dir(label: &str, value: &str) -> Result<PathBuf> {
    let v = value.trim();
    if v.is_empty() {
        return invalid(format!("请填写{label}"));
    }
    if !Path::new(v).is_absolute() {
        return invalid(format!("{label}必须是绝对路径"));
    }
    Ok(normalized(v))
}

fn validate_project(p: &Project) -> Result<()> {
    let name = &p.name;
    if name.trim().is_empty() {
        return invalid("项目名称不能为空");
    }
    if !valid_project(&p.package_name) {
        return invalid(format!(
            "项目「{name}」的包名只能包含字母、数字、点、下划线和连字符，且不能以点或连字符开头"
        ));
    }
    if !valid_branch(&p.mainline) {
        return invalid(format!("项目「{name}」的主线分支名无效"));
    }
    let mut dirs = vec![
        ("传输目录", require_dir("传输目录", &p.transfer_dir)?),
        ("镜像目录", require_dir("镜像目录", &p.mirror_dir)?),
    ];
    match &p.side {
        Side::Intranet(s) => {
            if s.gitlab_url.trim().is_empty() {
                return invalid(format!("项目「{name}」未填写 GitLab 地址"));
            }
            dirs.push(("工作仓库", require_dir("工作仓库", &s.work_dir)?));
        }
        Side::Extranet(s) => {
            if s.user_name.trim().is_empty() || s.user_email.trim().is_empty() {
                return invalid(format!("项目「{name}」未填写提交身份（姓名与邮箱）"));
            }
            dirs.push(("开发仓库", require_dir("开发仓库", &s.dev_repo)?));
            dirs.push(("工作区目录", require_dir("工作区目录", &s.workspace_root)?));
        }
    }
    for (i, (a, pa)) in dirs.iter().enumerate() {
        for (b, pb) in &dirs[i + 1..] {
            if pa == pb {
                return invalid(format!("项目「{name}」的{a}与{b}不能相同"));
            }
            if pa.starts_with(pb) || pb.starts_with(pa) {
                return invalid(format!("项目「{name}」的{a}与{b}不能相互包含"));
            }
        }
    }
    Ok(())
}

pub fn validate(config: &AppConfig) -> Result<()> {
    for (i, p) in config.projects.iter().enumerate() {
        validate_project(p)?;
        for q in &config.projects[i + 1..] {
            if p.id == q.id {
                return invalid("项目标识重复");
            }
            if p.name.trim() == q.name.trim() {
                return invalid(format!("项目名称「{}」重复", p.name));
            }
            if normalized(&p.mirror_dir) == normalized(&q.mirror_dir) {
                return invalid(format!(
                    "项目「{}」与「{}」使用了同一个镜像目录",
                    p.name, q.name
                ));
            }
        }
    }
    if let Some(active) = &config.active_project {
        project(config, active)?;
    }
    terminal::validate(&config.terminal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extranet(root: &Path) -> Project {
        let d = |n: &str| root.join(n).display().to_string();
        Project {
            id: "p1".into(),
            name: "演示".into(),
            package_name: "demo".into(),
            mainline: "main".into(),
            transfer_dir: d("transfer"),
            mirror_dir: d("mirror"),
            side: Side::Extranet(ExtranetSide {
                dev_repo: d("dev"),
                user_name: "张三".into(),
                user_email: "z@example.com".into(),
                workspace_root: d("ws"),
            }),
        }
    }

    #[test]
    fn rejects_nested_and_duplicate_dirs() {
        let root = tempfile::tempdir().unwrap();
        let ok = extranet(root.path());
        let config = AppConfig {
            projects: vec![ok.clone()],
            ..Default::default()
        };
        validate(&config).unwrap();

        let mut nested = ok.clone();
        nested.mirror_dir = root.path().join("transfer/mirror").display().to_string();
        let err = validate_project(&nested).unwrap_err().to_string();
        assert!(err.contains("不能相互包含"), "{err}");

        let mut relative = ok.clone();
        relative.transfer_dir = "transfer".into();
        assert!(validate_project(&relative).is_err());

        let mut bad_name = ok;
        bad_name.package_name = "-x".into();
        assert!(validate_project(&bad_name).is_err());
    }

    #[test]
    fn missing_v3_file_reports_legacy_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LEGACY_FILE), "{}").unwrap();
        let loaded = load(dir.path()).unwrap();
        assert!(loaded.legacy_detected);
        assert!(loaded.config.projects.is_empty());

        let config = AppConfig {
            projects: vec![extranet(dir.path())],
            active_project: Some("p1".into()),
            ..Default::default()
        };
        save(dir.path(), &config).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert!(!loaded.legacy_detected);
        assert_eq!(loaded.config, config);
    }

    #[test]
    fn terminal_defaults_to_system_and_is_validated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, r#"{"projects":[],"activeProject":null,"gitPath":null,"ovnfsPath":null,"theme":"system"}"#).unwrap();
        let loaded = load(dir.path()).unwrap();
        assert_eq!(loaded.config.terminal, Terminal::System);

        save(dir.path(), &loaded.config).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("terminal"), "{text}");

        let bad = AppConfig {
            terminal: Terminal::Preset { id: "nope".into() },
            ..Default::default()
        };
        assert!(save(dir.path(), &bad).is_err());
        let relative = AppConfig {
            terminal: Terminal::Custom {
                path: "bin/term".into(),
                args: vec![],
            },
            ..Default::default()
        };
        assert!(save(dir.path(), &relative).is_err());

        let custom = AppConfig {
            terminal: Terminal::Custom {
                path: std::env::current_exe().unwrap().display().to_string(),
                args: vec!["{dir}".into()],
            },
            ..Default::default()
        };
        save(dir.path(), &custom).unwrap();
        assert_eq!(load(dir.path()).unwrap().config, custom);
    }
}
