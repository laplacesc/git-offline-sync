//! 应用更新：查询 GitHub 最新正式发布，下载本平台产物并按校验文件核对 SHA-256，再安装重启。

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::error::{invalid, Result, SyncError};

const LATEST_URL: &str = "https://api.github.com/repos/laplacesc/git-offline-sync/releases/latest";

/// 本平台用于更新的产物后缀；其他平台没有应用内更新。
const PLATFORM_SUFFIX: Option<&str> = if cfg!(target_os = "macos") {
    Some("darwin_universal.zip")
} else if cfg!(target_os = "windows") {
    Some("windows_amd64-setup-no-webview2.exe")
} else {
    None
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// `major.minor.patch`，不带 `v`。
    pub version: String,
    pub notes: String,
    asset_name: String,
    asset_url: String,
    asset_size: u64,
    sums_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    body: Option<String>,
    prerelease: bool,
    draft: bool,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// 只接受 `1.2.3` 或 `v1.2.3`；带预发布或构建后缀的版本不参与更新。
fn parse_version(s: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = s
        .strip_prefix('v')
        .unwrap_or(s)
        .split('.')
        .map(|p| {
            p.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| p.parse().ok())?
        })
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// 最新发布不比 `current` 新时返回 `None`。
fn parse_release(json: &str, current: &str, suffix: &str) -> Result<Option<Release>> {
    let release: GhRelease = serde_json::from_str(json)?;
    let (Some(latest), Some(current)) = (parse_version(&release.tag_name), parse_version(current))
    else {
        return Ok(None);
    };
    if release.draft || release.prerelease || latest <= current {
        return Ok(None);
    }
    let version = latest.map(|n| n.to_string()).join(".");
    let find = |suffix: &str| {
        let name = format!("git-offline-sync_{version}_{suffix}");
        release.assets.iter().find(|a| a.name == name)
    };
    let (Some(asset), Some(sums)) = (find(suffix), find("checksums.txt")) else {
        return invalid("最新发布缺少本平台的更新文件或校验文件，请打开发布页手动下载。");
    };
    Ok(Some(Release {
        notes: release.body.unwrap_or_default().trim().to_string(),
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        sums_url: sums.browser_download_url.clone(),
        version,
    }))
}

fn network(error: impl std::fmt::Display) -> SyncError {
    SyncError::Invalid(format!(
        "无法连接到更新服务器，请检查网络。内网离线环境无法检查更新。（{error}）"
    ))
}

/// 与旧更新器一样使用系统代理和系统证书库。`timeout` 限制连接和每次读取，不限制下载总时长。
fn client(timeout: Duration) -> Result<Client> {
    Client::builder()
        .timeout(timeout)
        .user_agent(concat!("git-offline-sync/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(network)
}

fn get(client: &Client, url: &str) -> Result<Response> {
    let response = client.get(url).send().map_err(network)?;
    match response.status().as_u16() {
        200..=299 => Ok(response),
        403 | 429 => invalid("GitHub 访问次数已达上限，请稍后重试或打开发布页手动下载。"),
        status => Err(network(format!("HTTP {status}"))),
    }
}

fn get_text(client: &Client, url: &str) -> Result<String> {
    get(client, url)?.text().map_err(network)
}

/// 阻塞。已是最新正式版本时返回 `None`。
pub fn check(timeout: Duration) -> Result<Option<Release>> {
    let Some(suffix) = PLATFORM_SUFFIX else {
        return invalid("当前平台不支持应用内更新，请打开发布页手动下载。");
    };
    let json = get_text(&client(timeout)?, LATEST_URL)?;
    parse_release(&json, env!("CARGO_PKG_VERSION"), suffix)
}

/// 从 `sha256sum` 格式的校验文件中取 `name` 的哈希。
fn expected_sha256<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines()
        .filter_map(|line| line.split_once("  "))
        .find_map(|(hash, file)| (file == name).then_some(hash))
}

/// 阻塞。下载并校验，返回更新文件路径；`progress` 接收 0–100 的百分比。
pub fn download(release: &Release, progress: impl FnMut(u8)) -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    check_replaceable(&current_bundle()?)?;
    let client = client(Duration::from_secs(30))?;
    let sums = get_text(&client, &release.sums_url)?;
    let Some(expected) = expected_sha256(&sums, &release.asset_name) else {
        return invalid("校验文件中没有本平台的更新文件，请打开发布页手动下载。");
    };
    let body = get(&client, &release.asset_url)?;
    // 固定目录：每次下载前清掉上次更新留下的文件。
    let dir = std::env::temp_dir().join("git-offline-sync-update");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let path = dir.join(&release.asset_name);
    let saved = save_verified(body, release.asset_size, &path, expected, progress);
    if saved.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    saved.map(|()| path)
}

fn save_verified(
    mut reader: impl Read,
    total: u64,
    path: &Path,
    expected: &str,
    mut progress: impl FnMut(u8),
) -> Result<()> {
    let mut file = File::create(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let (mut done, mut reported) = (0u64, 0u8);
    loop {
        let n = reader.read(&mut buf).map_err(network)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        done += n as u64;
        let percent = (done * 100 / total.max(1)).min(100) as u8;
        if percent > reported {
            reported = percent;
            progress(percent);
        }
    }
    file.sync_all()?;
    if format!("{:x}", hasher.finalize()) != expected {
        return invalid("更新文件校验失败，已停止更新，请重试或打开发布页手动下载。");
    }
    Ok(())
}

/// 启动安装；成功返回后调用方必须立即退出应用。
#[cfg(target_os = "windows")]
pub fn install(installer: &Path, _identifier: &str) -> Result<()> {
    // Tauri NSIS 参数：被动界面、装完重启应用、按更新方式安装。
    Command::new(installer)
        .args(["/P", "/R", "/UPDATE"])
        .spawn()?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn install(archive: &Path, identifier: &str) -> Result<()> {
    let current = current_bundle()?;
    let staging = archive.with_extension("d");
    let unzipped = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .args([archive, &staging])
        .status()?;
    if !unzipped.success() {
        return invalid("无法解压更新文件，请打开发布页手动下载。");
    }
    let new = staging.join("GitOfflineSync.app");
    let found = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw"])
        .arg(new.join("Contents/Info.plist"))
        .output()?;
    if String::from_utf8_lossy(&found.stdout).trim() != identifier {
        return invalid("更新文件不是本应用，已停止更新。");
    }
    swap_after_exit(
        std::process::id(),
        &current,
        &new,
        &staging,
        "/usr/bin/open",
    )?;
    Ok(())
}

/// 运行中的应用不能替换自己：由独立脚本等进程退出后交换，失败时恢复旧版本。
#[cfg(target_os = "macos")]
fn swap_after_exit(
    pid: u32,
    current: &Path,
    new: &Path,
    staging: &Path,
    open: &str,
) -> std::io::Result<std::process::Child> {
    const SCRIPT: &str = r#"
while kill -0 "$PID" 2>/dev/null; do sleep 0.2; done
if mv "$CUR" "$OLD"; then
  if mv "$NEW" "$CUR"; then
    xattr -dr com.apple.quarantine "$CUR" 2>/dev/null
    rm -rf "$STAGING"
  else
    rm -rf "$CUR"
    mv "$OLD" "$CUR"
  fi
fi
"$OPEN" "$CUR"
"#;
    Command::new("/bin/sh")
        .args(["-c", SCRIPT])
        .env("PID", pid.to_string())
        .env("CUR", current)
        .env("NEW", new)
        .env("OLD", staging.join("previous.app"))
        .env("STAGING", staging)
        .env("OPEN", open)
        .spawn()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn install(_file: &Path, _identifier: &str) -> Result<()> {
    invalid("当前平台不支持应用内更新，请打开发布页手动下载。")
}

/// 当前运行的 `.app`：可执行文件位于 `X.app/Contents/MacOS/`。
#[cfg(target_os = "macos")]
fn current_bundle() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    match exe.ancestors().nth(3) {
        Some(app) if app.extension().is_some_and(|e| e == "app") => Ok(app.to_path_buf()),
        _ => invalid("应用不是从 .app 启动，无法应用内更新。"),
    }
}

/// 从 DMG 直接运行或目录只读时，在下载前就拒绝。
#[cfg(target_os = "macos")]
fn check_replaceable(app: &Path) -> Result<()> {
    let parent = app.parent().unwrap_or(app);
    if tempfile::tempfile_in(parent).is_err() {
        return invalid(format!(
            "没有写入 {} 的权限，无法更新。请先把应用移到“应用程序”文件夹，或从发布页手动下载安装。",
            parent.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r##"{
        "tag_name": "v3.10.0", "prerelease": false, "draft": false,
        "body": "# v3.10.0 — 2026-12-25\r\n\r\n## 修复\r\n- x\r\n",
        "assets": [
          {"name": "git-offline-sync_3.10.0_darwin_universal.zip", "browser_download_url": "https://x/zip", "size": 3},
          {"name": "git-offline-sync_3.10.0_checksums.txt", "browser_download_url": "https://x/sums", "size": 100}
        ]
    }"##;
    const MAC: &str = "darwin_universal.zip";

    #[test]
    fn only_plain_versions_are_compared_numerically() {
        assert!(parse_version("v3.10.0") > parse_version("3.9.9"));
        for bad in ["", "v", "1.2", "1.2.3.4", "1..2", "1.2.3-rc.1", "+1.2.3"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn offers_only_newer_stable_releases() {
        let release = parse_release(RELEASE, "3.9.0", MAC).unwrap().unwrap();
        assert_eq!(release.version, "3.10.0");
        assert_eq!(release.asset_url, "https://x/zip");
        assert_eq!(release.sums_url, "https://x/sums");
        assert!(release.notes.ends_with("- x"));
        assert_eq!(parse_release(RELEASE, "3.10.0", MAC).unwrap(), None);
        for flag in ["prerelease", "draft"] {
            let json = RELEASE.replace(&format!("\"{flag}\": false"), &format!("\"{flag}\": true"));
            assert_eq!(parse_release(&json, "3.9.0", MAC).unwrap(), None);
        }
    }

    #[test]
    fn missing_asset_or_checksums_is_an_error() {
        assert!(parse_release(RELEASE, "3.9.0", "windows_amd64.exe").is_err());
        let json = RELEASE.replace("checksums.txt", "other.txt");
        assert!(parse_release(&json, "3.9.0", MAC).is_err());
    }

    #[test]
    fn download_must_match_the_listed_hash() {
        // sha256("abc")
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let sums = format!("{}  a.zip.old\n{abc}  a.zip\n", "0".repeat(64));
        assert_eq!(expected_sha256(&sums, "a.zip"), Some(abc));
        assert_eq!(expected_sha256(&sums, "zip"), None);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let mut seen = Vec::new();
        save_verified(&b"abc"[..], 3, &path, abc, |p| seen.push(p)).unwrap();
        assert_eq!(
            (fs::read(&path).unwrap(), seen),
            (b"abc".to_vec(), vec![100])
        );
        assert!(save_verified(&b"abd"[..], 3, &path, abc, |_| {}).is_err());
    }

    #[test]
    #[ignore = "访问 GitHub"]
    fn reaches_the_real_release_api() {
        let json = get_text(&client(Duration::from_secs(15)).unwrap(), LATEST_URL).unwrap();
        assert!(serde_json::from_str::<GhRelease>(&json).is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swap_replaces_the_app_and_restores_it_on_failure() {
        for new_exists in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let (current, staging) = (dir.path().join("My App.app"), dir.path().join("staging"));
            let new = staging.join("GitOfflineSync.app");
            fs::create_dir_all(&current).unwrap();
            fs::create_dir_all(&staging).unwrap();
            fs::write(current.join("v"), "old").unwrap();
            if new_exists {
                fs::create_dir(&new).unwrap();
                fs::write(new.join("v"), "new").unwrap();
            }
            let mut exited = Command::new("/usr/bin/true").spawn().unwrap();
            exited.wait().unwrap();
            swap_after_exit(exited.id(), &current, &new, &staging, "/usr/bin/true")
                .unwrap()
                .wait()
                .unwrap();
            let expected = if new_exists { "new" } else { "old" };
            assert_eq!(fs::read_to_string(current.join("v")).unwrap(), expected);
        }
    }
}
