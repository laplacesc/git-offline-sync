//! Git bundle 原语：创建、校验、列出引用、只解包对象。

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

use super::{redact, Git};
use crate::args;
use crate::core::error::{invalid, Result, SyncError};

/// 只保留分支与标签。
fn public(name: &str) -> bool {
    name.starts_with("refs/heads/") || name.starts_with("refs/tags/")
}

/// `bundle create --stdin` + `bundle verify`。没有可打包的对象时返回 `false`。
pub fn create(g: &Git, cwd: &Path, file: &Path, revisions: &[String]) -> Result<bool> {
    // 修订列表走 stdin，避免成千上万个引用撑爆命令行。
    let input = revisions.join("\n") + "\n";
    let out = g.exec(
        Some(cwd),
        &args!["bundle", "create", file, "--stdin"],
        Some(&input),
        true,
    )?;
    if !out.ok() {
        let _ = fs::remove_file(file);
        if out.stderr.contains("empty bundle") {
            return Ok(false);
        }
        return Err(SyncError::Git {
            cmd: "git bundle create".into(),
            code: out.code,
            stderr: redact(out.stderr.trim()),
        });
    }
    if let Err(e) = g.run(cwd, args!["bundle", "verify", file]) {
        let _ = fs::remove_file(file);
        return Err(e);
    }
    Ok(true)
}

/// bundle 声明的分支与标签。
fn list_heads(g: &Git, cwd: &Path, file: &Path) -> Result<BTreeMap<String, String>> {
    let out = g.query(cwd, args!["bundle", "list-heads", file])?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let (sha, name) = l.trim().split_once(' ')?;
            public(name).then(|| (name.to_string(), sha.to_string()))
        })
        .collect())
}

/// 由 bundle 头决定对象格式：v2 与没有 `@object-format` 的 v3 都是 SHA-1。
pub fn object_format(file: &Path) -> Result<String> {
    let mut lines = BufReader::new(fs::File::open(file)?).lines();
    match lines.next().transpose()?.as_deref() {
        Some("# v2 git bundle") => return Ok("sha1".into()),
        Some("# v3 git bundle") => {}
        _ => return invalid("不是受支持的 Git bundle 文件"),
    }
    let mut format = None;
    for line in lines {
        let line = line?;
        if !line.starts_with('@') {
            break;
        }
        if let Some(value) = line.strip_prefix("@object-format=") {
            if format.is_some() || !matches!(value, "sha1" | "sha256") {
                return invalid("bundle 对象格式无效或不受支持");
            }
            format = Some(value.to_string());
        }
    }
    Ok(format.unwrap_or_else(|| "sha1".into()))
}

/// 导出后校验：bundle 声明的引用与 `wanted` 一致；bundle 省略的引用必须已被
/// 排除基线完全覆盖（否则对端无法得到这些对象）。
pub fn validate_snapshot(
    g: &Git,
    repo: &Path,
    file: &Path,
    wanted: &BTreeMap<String, String>,
    baseline: &[String],
) -> Result<()> {
    let advertised = list_heads(g, repo, file)?;
    if advertised
        .iter()
        .any(|(name, sha)| wanted.get(name) != Some(sha))
    {
        return invalid("清单与 bundle 引用不一致，请刷新后重试");
    }
    let missing: Vec<&String> = wanted
        .iter()
        .filter(|(name, _)| !advertised.contains_key(*name))
        .map(|(_, sha)| sha)
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    if baseline.is_empty() {
        return invalid("bundle 缺少快照引用且基线无法满足，请刷新后重试");
    }
    let input = missing
        .iter()
        .map(|s| s.to_string())
        .chain(baseline.iter().map(|oid| format!("^{oid}")))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let uncovered = g.query_stdin(
        repo,
        args!["rev-list", "--objects", "--no-object-names", "--stdin"],
        &input,
    )?;
    if !uncovered.trim().is_empty() {
        return invalid("bundle 缺少快照引用且基线无法满足，请刷新后重试");
    }
    Ok(())
}

/// 只写入对象库、不改任何引用；然后校验 `wanted` 的每个对象都存在、
/// 分支指向提交、且全部可达对象完整。`wanted` 必须与 bundle 声明一致。
pub fn unpack(g: &Git, repo: &Path, file: &Path, wanted: &BTreeMap<String, String>) -> Result<()> {
    g.run(repo, args!["bundle", "verify", file])?;
    let advertised = list_heads(g, repo, file)?;
    for (name, sha) in &advertised {
        if wanted.get(name) != Some(sha) {
            return invalid(format!("清单与 bundle 引用不一致：{name}"));
        }
    }
    if wanted.is_empty() {
        return invalid("包中没有可导入的分支或标签");
    }
    // unbundle 只写对象库，不写本地引用、FETCH_HEAD 或已检出分支。
    g.run(repo, args!["bundle", "unbundle", file])?;
    verify_objects(g, repo, wanted)
}

/// 引用对象齐全、分支指向提交、可达对象连通。
fn verify_objects(g: &Git, repo: &Path, wanted: &BTreeMap<String, String>) -> Result<()> {
    let input = wanted.values().cloned().collect::<Vec<_>>().join("\n") + "\n";
    let checked = g.query_stdin(
        repo,
        args!["cat-file", "--batch-check=%(objectname) %(objecttype)"],
        &input,
    )?;
    let lines: Vec<_> = checked.lines().collect();
    if lines.len() != wanted.len() {
        return invalid("无法完整验证包中的引用对象");
    }
    for ((name, sha), line) in wanted.iter().zip(lines) {
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.len() != 2
            || parts[0] != sha
            || parts[1] == "missing"
            || (name.starts_with("refs/heads/") && parts[1] != "commit")
        {
            return invalid(format!("包缺少引用对象或分支未指向提交：{name}（{sha}）"));
        }
    }
    let out = g.exec(
        Some(repo),
        &args!["rev-list", "--objects", "--quiet", "--stdin"],
        Some(&input),
        false,
    )?;
    if !out.ok() {
        return invalid(format!("包中的对象不完整：{}", redact(out.stderr.trim())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_object_format_from_header() {
        let dir = tempfile::tempdir().unwrap();
        let v2 = dir.path().join("a.bundle");
        fs::write(&v2, "# v2 git bundle\nabc refs/heads/main\n\n").unwrap();
        assert_eq!(object_format(&v2).unwrap(), "sha1");
        let v3 = dir.path().join("b.bundle");
        fs::write(
            &v3,
            "# v3 git bundle\n@object-format=sha256\nabc refs/heads/main\n\n",
        )
        .unwrap();
        assert_eq!(object_format(&v3).unwrap(), "sha256");
        let bad = dir.path().join("c.bundle");
        fs::write(&bad, "PK\x03\x04").unwrap();
        assert!(object_format(&bad).is_err());
    }
}
