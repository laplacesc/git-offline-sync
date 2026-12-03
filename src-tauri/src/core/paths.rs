//! 打开目录 / 定位文件 / 打开终端前的路径范围校验：只允许当前项目配置的目录及工作区目录。

use std::path::{Path, PathBuf};

use super::config::{Project, Side};
use super::error::{invalid, Result};

/// 项目配置中的目录（不含工作区列表中的目录）。
pub fn project_roots(p: &Project) -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(&p.transfer_dir), PathBuf::from(&p.mirror_dir)];
    match &p.side {
        Side::Intranet(s) => roots.push(PathBuf::from(&s.work_dir)),
        Side::Extranet(s) => {
            roots.push(PathBuf::from(&s.dev_repo));
            roots.push(PathBuf::from(&s.workspace_root));
        }
    }
    roots
}

/// 校验 `path` 位于某个根目录（或就是根目录），返回解析后的真实路径。
/// 两边都解析符号链接后比较；不存在的根目录忽略。
pub fn check(path: &Path, roots: &[PathBuf]) -> Result<PathBuf> {
    let real = match path.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            return invalid(format!("目录不存在：{}", path.display()));
        }
    };
    let inside = roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|root| real.starts_with(&root));
    if !inside {
        return invalid(format!("路径不属于当前项目：{}", path.display()));
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_paths_inside_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("transfer");
        let other = tmp.path().join("transfer-other");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(root.join("sub/a.bundle"), "x").unwrap();
        let roots = vec![root.clone(), tmp.path().join("missing-root")];

        assert!(check(&root, &roots).is_ok());
        let file = check(&root.join("sub/a.bundle"), &roots).unwrap();
        assert!(file.ends_with("sub/a.bundle"));
        // 前缀相同但不是子目录。
        let err = check(&other, &roots).unwrap_err().to_string();
        assert!(err.contains("路径不属于当前项目"), "{err}");
        // `..` 跳出根目录。
        let err = check(&root.join("sub/../../transfer-other"), &roots)
            .unwrap_err()
            .to_string();
        assert!(err.contains("路径不属于当前项目"), "{err}");
        let err = check(&root.join("gone"), &roots).unwrap_err().to_string();
        assert!(err.contains("目录不存在"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn resolves_symlinks_on_both_sides() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let link_root = tmp.path().join("link-root");
        std::os::unix::fs::symlink(&real, &link_root).unwrap();
        // 根目录通过符号链接配置，请求使用真实路径。
        assert!(check(&real, std::slice::from_ref(&link_root)).is_ok());
        // 根目录内指向外部的符号链接被拒绝。
        std::os::unix::fs::symlink(&outside, real.join("escape")).unwrap();
        let err = check(&link_root.join("escape"), &[link_root])
            .unwrap_err()
            .to_string();
        assert!(err.contains("路径不属于当前项目"), "{err}");
    }
}
