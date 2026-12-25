# Git Offline Sync _(git-offline-sync)_

<p align="center">
  <img src="assets/icon/app-icon-windows.svg" alt="Git Offline Sync" width="128" height="128">
</p>

[![standard-readme compliant](https://img.shields.io/badge/readme%20style-standard-brightgreen.svg)](https://github.com/RichardLitt/standard-readme)

Sync Git repositories between an offline intranet and the internet via git bundle

English | [简体中文](README.zh.md)

Move code between an intranet GitLab and an internet-connected development machine using USB drives or other removable media. On the intranet side, GitLab branches and tags are packed into Git Bundle update packages. The external side imports them, you develop in workspaces, and new commits are packed into a return package that goes back to the intranet, where you review it and push to GitLab. The two sides never need a direct network connection.

Windows and macOS are supported.

## Table of Contents

- [Security](#security)
- [Install](#install)
- [Usage](#usage)
- [Development and verification](#development-and-verification)
- [Packaging and releases](#packaging-and-releases)
- [Maintainers](#maintainers)
- [Contributing](#contributing)
- [License](#license)

## Security

- **Only import packages from trusted sources.** The app verifies the manifest, file size and SHA-256, repository identity, sequence number, refs, and Git objects; these checks are not equivalent to digital signature authentication.
- Before import, a package is copied to a private copy and verified, and writes happen only after verification passes. Refs are replaced in a single compare-and-swap, and the import record is written last.
- Pushing is disabled on the external mirror, and the push URL of the external development repository is disabled; pushes are performed only from the intranet work repository.
- Push confirmation is bound to the source commit, target ref, remote URL, and old remote commit, and uses an explicit lease; a plan can be executed only once.
- The app does not touch uncommitted changes. Do not manually delete recovery logs, state backups, export staging directories, or lock files to get around the protections.
- Logs hide common URL credentials and token parameters but do not detect every secret; check them yourself before sharing.

## Install

Installers can be copied to offline machines and installed there.

| Environment | Installer | Notes |
| --- | --- | --- |
| Windows x64, first offline install | `*-setup-with-webview2.exe` | Includes the WebView2 offline installer |
| Windows x64, WebView2 already installed | `*-setup-no-webview2.exe` | Smaller; also used for in-app updates |
| macOS Intel / Apple Silicon | `*_universal.dmg` | Universal installer for both architectures |

Get the installer for your platform from the [latest release](https://github.com/laplacesc/git-offline-sync/releases/latest), or download it with the GitHub CLI:

```bash
# Windows x64, first offline install
gh release download --repo laplacesc/git-offline-sync --pattern '*-setup-with-webview2.exe'
# Windows x64, WebView2 already installed
gh release download --repo laplacesc/git-offline-sync --pattern '*-setup-no-webview2.exe'
# macOS Intel / Apple Silicon
gh release download --repo laplacesc/git-offline-sync --pattern '*_universal.dmg'
```

When you first open the unsigned macOS package, try right-clicking the app and choosing "Open". If the system still blocks it, check the prompt under "System Settings → Privacy & Security".

After installing, confirm under Settings → Runtime environment (设置 → 运行环境) that Git (and ovnfs on the external side) is detected. If it is not on PATH, you can specify the executable path. This is also where you choose the terminal used by "Open in terminal" (在终端中打开): the system default, an installed preset terminal, or a custom program. The fonts, icons, styles, and scripts needed offline ship with the app, with no reliance on online CDNs. Accessing GitLab and checking for app updates still require a network.

### Dependencies

Both sides need **Git ≥ 2.36**. To use ovnfs workspaces on the external side, you also need **ovnfs ≥ 0.12** (without it, only git worktree workspaces are available).

### Updating

#### Upgrading from v2

v3 uses a new package format (manifest `format: 3`) and a new configuration file, and does not read v2 configuration or packages:

1. Upgrade both sides to v3 and recreate your projects in "Settings" (设置); you can reuse the existing directories.
2. The first export on the intranet side produces a full package in a new sequence group; when importing on the external side, confirm "Start a new sequence group" (开始新的序号组).
3. Finish any incomplete v2 returns before upgrading. Patch returns have been removed in v3.

## Usage

The app is a desktop GUI: launch the installed app and follow the steps below, or run it from a source checkout.

### Run from source

You need Node ≥ 22.13, pnpm 11.5.0, Rust stable, and the [Tauri v2 build environment](https://v2.tauri.app/start/prerequisites/) for your platform. CI uses Rust 1.98.1.

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

### 1. Create a project

A project corresponds to one GitLab repository. Create a project in the app on both the intranet and external sides; the **package name prefix** (包名前缀) and **mainline branch** (主线分支) must match on both.

| Field | Intranet | External |
| --- | --- | --- |
| Transfer directory (传输目录) | Where update packages are exported to and return packages are read from (USB drive or shared directory) | Where update packages are read from and return packages are exported to |
| Mirror directory (镜像目录) | Bare mirror cloned from GitLab, created by the app | External mirror, created when the first full package is imported; pushing is disabled |
| Other | GitLab URL; work repository (工作仓库, a normal clone that receives returns and pushes them) | Development repository (开发仓库, cloned from the external mirror), commit identity, workspace root directory |

All directories must be distinct and must not contain one another. The app does not modify directories you have not configured.

### 2. Intranet → external

1. Intranet "Overview" (概览): the first time, click **Create mirror from GitLab** (从 GitLab 建立镜像); after that, click **Export update package** (导出更新包), which fetches from GitLab first by default. The first export produces a full package, and later exports produce incremental packages only; no package is generated when GitLab has not changed.
2. Copy the `.bundle` and the `.manifest.json` with the same name from the transfer directory to the transfer directory on the external side.
3. The import queue on the external "Overview" (概览) lists the status of each package: **Next** (下一个), **Needs confirmation** (需确认), **Gap** (缺口), **Imported** (已导入), or **Unavailable** (不可用). Click **Import next package** (导入下一包), review the ref changes, and import. After the import, the development repository's `origin/*` and tags are synced automatically; local branches and uncommitted changes are left untouched.

![Intranet overview: fetch the mirror from GitLab and export update packages](docs/images/intranet-overview.png)

![External overview: import queue sequence checks and development repository sync](docs/images/extranet-overview.png)

Sequence numbers are counted per "sequence group" (序号组). Incremental packages must be imported one by one in sequence; if any are missing, the missing numbers are listed. The following cases require explicit confirmation in a dialog, and the core layer enforces the same check:

- a full package that skips several incremental packages in the same sequence group;
- a full package older than one already imported (rollback);
- a full package from another sequence group (appears when the intranet side re-exports after losing its state).

If the intranet side loses its export records (for example, after a reinstall), the next export automatically starts a new sequence group and exports a full package.

### 3. Develop on the external side

The "Workspaces" (工作区) page gives each branch its own directory:

- **git worktree**: the directory is created under the workspace root, and commits go straight into the development repository.
- **ovnfs**: a copy-on-write checkout created in seconds. Commits stay in the ovnfs checkout; you must click **Collect commits** (收回提交) to bring them into the development repository before they can be returned.

A new workspace can create a new branch from the mirror branch `origin/<base>` (the base is recorded and used at return time), or use an existing branch in the development repository. A branch's base is taken from the following, in order: the base recorded by the app, the tracked upstream `origin/<branch>`, the base recorded for the workspace the branch is in, and the configured mainline branch. Return export records the inferred base and warns when it falls back to the mainline. A branch can be used by only one workspace at a time. Deleting a workspace does not delete the branch; if there are uncommitted changes or uncollected commits, a second confirmation is required.

Worktrees created outside the app with `git worktree add` and checkouts created with `ovnfs new` are listed too, marked "External" (外部). For an external git worktree you can only open the directory and a terminal; delete it with `git worktree remove`. For an external ovnfs checkout you can also collect commits and refresh `origin/*`.

![External workspaces: manage the main worktree, ovnfs copy-on-write workspaces, and git worktrees](docs/images/extranet-workspaces.png)

### 4. External → intranet

1. The external "Return export" (回传导出) page lists by default the branches that have new commits or still have uncollected commits; check **Show all branches** (显示全部分支) to see the other local branches. If there are uncollected ovnfs commits, click **Collect first** (先收回), then select branches and click **Export return package** (导出回传包). A return package contains only commits that are already in the development repository and not in the mirror; return sequence numbers are assigned centrally by the external mirror.
2. Copy the return package to the intranet transfer directory. On the intranet "Returns" (回传) page, select the package and click **Receive** (接收). Branches are received into the work repository as `review/<number>/<original-branch>`; if dependencies are missing, the app fetches from GitLab once automatically. Receiving the same package again has no side effects.
3. For each branch you can **Fast-forward local branch** (快进本地分支), which is refused if the branch has diverged or its checkout directory has changes, or **Push…** (推送…). Before pushing, the app freezes a plan and shows the source commit, target branch, remote URL, current remote commit, and the commits to be pushed. A non-fast-forward push requires an extra checkbox and only overwrites with an explicit lease. After pushing, the remote is read again to verify the result; if it cannot be verified, "Result unknown" (结果未知) is shown.
4. When you are done, click **Clean up received branches** (清理接收分支). This deletes only `review/` branches and keeps the receive records and local branches.

Branch names on the Return export and Returns pages have a copy button next to them, so you can copy the full branch name into a terminal or GitLab; the branch name text can also be selected manually.

![External return export: check uncollected commits and export the return package](docs/images/extranet-return-export.png)

![Intranet return receipt: isolated review branches, then fast-forward or push to GitLab](docs/images/intranet-returns.png)

![Push confirmation dialog: check the target branch, commit list, and non-fast-forward lease confirmation](docs/images/intranet-push-confirm.png)

### Operations, logs, and cancellation

Only one modifying operation runs at a time; other buttons explain why they are unavailable. The log panel at the bottom of the window shows the Git commands executed and their output, and the status bar lets you cancel the running operation. Each Git command can run for at most 30 minutes.

## Development and verification

The stack is **Rust + Tauri v2 + React + TypeScript**. UI components are maintained locally in `src/ui/` on top of Radix primitives, styling uses Tailwind CSS v4, and the visual baseline is the Stitch design in `design/stitch/`. The commands and types called by the frontend are generated by tauri-specta into `src/bindings.ts`. See [AGENTS.md](AGENTS.md) for project conventions.

To set up a development environment, see [Run from source](#run-from-source).

Before committing, run the commands that match the scope of your change:

```bash
pnpm test
pnpm build
pnpm check:version
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

After changing Rust commands or their types, `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` regenerates `src/bindings.ts`; CI checks that the generated output matches what is committed. ovnfs-related tests are skipped when ovnfs is not installed. Browser tests with mocked IPC are not a substitute for acceptance testing of the native Windows/macOS app. Requirements and archived change records are in `openspec/`: `openspec/specs/` holds the current spec for each capability, and behavior changes are proposed in `openspec/changes/` first.

## Packaging and releases

Local packaging:

```bash
pnpm tauri build
```

Before a release, update the app version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json` together, and create `docs/releases/v<version>.md`. The Release title is `v<version> — <publish date>`, so the file starts with a `##` section; sections follow the [release notes template](https://githubstart.com/zh-Hans/guides/github-release-notes-template/), and publishing stops if the file does not match it (check with `node scripts/check-release-notes.mjs v<version>`).

After you push a `v<version>` tag, [GitHub Actions](.github/workflows/build.yml) runs tests on Windows and macOS, then builds the two Windows installers and the macOS Universal installer. Version tags containing `-` are published as prereleases.

The release pipeline verifies the installers, update archive, release notes, and the SHA-256 of downloaded files, and publishes the Release only after everything passes. If upload or verification fails, the draft is kept for retry. In-app updates query the latest Release through the GitHub API and verify the download against `git-offline-sync_<version>_checksums.txt`, which lists the SHA-256 of every other file.

## Maintainers

[@laplacesc](https://github.com/laplacesc)

## Contributing

Ask questions and report problems in the [issues](https://github.com/laplacesc/git-offline-sync/issues). Pull requests are accepted. Before committing, run the checks listed under [Development and verification](#development-and-verification); propose behavior changes in `openspec/changes/` first.

## License

[MIT](LICENSE) © laplacesc
