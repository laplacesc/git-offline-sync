# Git 离线同步 _(git-offline-sync)_

<p align="center">
  <img src="assets/icon/app-icon-windows.svg" alt="Git 离线同步" width="128" height="128">
</p>

[![standard-readme compliant](https://img.shields.io/badge/readme%20style-standard-brightgreen.svg)](https://github.com/RichardLitt/standard-readme)

通过 git bundle 在离线内网与互联网之间同步 Git 仓库

[English](README.md) | 简体中文

通过 U 盘等移动介质，在内网 GitLab 与外网开发机之间传递代码。内网把 GitLab 的分支和标签打成 Git Bundle 更新包；外网导入后在工作区里开发，再把新提交打成回传包带回内网，确认后推送到 GitLab。两端无需直接联网。

支持 Windows 和 macOS。

## 目录

- [安全](#安全)
- [安装](#安装)
- [使用](#使用)
- [开发与验证](#开发与验证)
- [打包与发布](#打包与发布)
- [维护者](#维护者)
- [贡献](#贡献)
- [许可证](#许可证)

## 安全

- **只导入可信来源的包。** 应用会校验清单、文件大小和 SHA-256、仓库身份、序号、引用和 Git 对象；这些校验不等同于数字签名认证。
- 包在导入前复制为私有副本再校验，校验通过后才写入；引用一次性以比较并交换方式替换，最后才写入导入记录。
- 外网镜像禁止推送，外网开发仓库的 push 地址被禁用；推送只在内网工作仓库执行。
- 推送确认绑定源提交、目标引用、远程地址和远程旧提交，并使用显式 lease；计划只能执行一次。
- 应用不会改动未提交的修改。不要手动删除恢复日志、状态备份、导出暂存目录或锁文件来绕过保护。
- 日志会隐藏常见 URL 凭据和令牌参数，但不会检测所有秘密；分享日志前请自行检查。

## 安装

安装包可复制到离线机器安装。

| 使用环境 | 安装包 | 说明 |
| --- | --- | --- |
| Windows x64，首次离线安装 | `*-setup-with-webview2.exe` | 包含 WebView2 离线安装程序 |
| Windows x64，已有 WebView2 | `*-setup-no-webview2.exe` | 体积较小，也用于应用内更新 |
| macOS Intel / Apple Silicon | `*_universal.dmg` | Universal 安装包，适用于两种架构 |

从[最新发布版本](https://github.com/laplacesc/git-offline-sync/releases/latest)获取对应平台的安装包，或用 GitHub CLI 下载：

```bash
# Windows x64，首次离线安装
gh release download --repo laplacesc/git-offline-sync --pattern '*-setup-with-webview2.exe'
# Windows x64，已有 WebView2
gh release download --repo laplacesc/git-offline-sync --pattern '*-setup-no-webview2.exe'
# macOS Intel / Apple Silicon
gh release download --repo laplacesc/git-offline-sync --pattern '*_universal.dmg'
```

macOS 未签名安装包首次打开时，可尝试右键应用选择“打开”；如果系统仍拦截，请在“系统设置 → 隐私与安全性”中检查提示。

安装后在「设置 → 运行环境」确认 Git（以及外网的 ovnfs）检测成功；不在 PATH 时可以指定可执行文件路径。「在终端中打开」使用的终端也在这里选择：系统默认、本机已安装的预设终端或自定义程序。离线运行所需的字体、图标、样式和脚本随应用提供，不依赖在线 CDN。访问 GitLab、检查应用更新仍需要网络。

### 依赖

两端都需要 **Git ≥ 2.36**。外网如需 ovnfs 工作区，另需安装 **ovnfs ≥ 0.12**（未安装时只能使用 git worktree 工作区）。

### 更新

#### 从 v2 升级

v3 使用新的包格式（清单 `format: 3`）和新的配置文件，不读取 v2 的配置和包：

1. 两端都升级到 v3，在「设置」中重新建立项目（可以沿用原来的目录）。
2. 内网第一次导出会生成新序号组的全量包；外网导入时确认“开始新的序号组”。
3. v2 未完成的回传请在升级前处理完。Patch 回传在 v3 中已移除。

## 使用

本应用是桌面图形界面程序：启动已安装的应用后按下面的步骤操作，也可以从源码运行。

### 从源码运行

需要 Node ≥ 22.13、pnpm 11.5.0、Rust stable，以及对应平台的 [Tauri v2 构建环境](https://v2.tauri.app/start/prerequisites/)。CI 使用 Rust 1.98.1。

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

### 1. 建立项目

一个项目对应一个 GitLab 仓库。在内网和外网的应用里各建一个项目，两边的 **包名前缀** 和 **主线分支** 必须一致。

| 字段 | 内网 | 外网 |
| --- | --- | --- |
| 传输目录 | 导出更新包、读取回传包的位置（U 盘或共享目录） | 读取更新包、导出回传包的位置 |
| 镜像目录 | 从 GitLab 克隆的裸镜像，由应用创建 | 外网镜像，导入第一个全量包时创建，禁止推送 |
| 其他 | GitLab 地址；工作仓库（接收回传并推送的普通克隆） | 开发仓库（从外网镜像克隆）、提交身份、工作区根目录 |

各目录必须互不相同且不能相互包含。应用不会修改你没有配置的目录。

### 2. 内网 → 外网

1. 内网「概览」：第一次使用点 **从 GitLab 建立镜像**；之后点 **导出更新包**（默认先从 GitLab 拉取）。第一次导出全量包，之后只导出增量包；GitLab 没有变化时不生成包。
2. 把传输目录中的 `.bundle` 和同名 `.manifest.json` 一起拷贝到外网的传输目录。
3. 外网「概览」的导入队列会列出每个包的状态：**下一个**、**需确认**、**缺口**、**已导入**、**不可用**。点 **导入下一包**，核对引用变化后导入。导入完成后自动同步开发仓库的 `origin/*` 和标签，不会改动本地分支和未提交的修改。

![内网概览：从 GitLab 拉取镜像并导出更新包](docs/images/intranet-overview.png)

![外网概览：导入队列序号校验与开发仓库同步](docs/images/extranet-overview.png)

序号按“序号组”计算。增量包必须按序号逐个导入；缺号时会列出缺少的序号。以下情况需要在确认对话框中明确确认，核心层同样校验：

- 同一序号组中跳过若干增量包的全量包；
- 比已导入更旧的全量包（回退）；
- 另一个序号组的全量包（内网状态丢失后重新导出时出现）。

内网的导出记录丢失时（例如重装），下次导出会自动开始新的序号组并导出全量包。

### 3. 在外网开发

「工作区」页为每个分支开一个独立目录：

- **git worktree**：目录建在工作区根目录下，提交直接进入开发仓库。
- **ovnfs**：写时复制检出，秒级创建。提交留在 ovnfs 检出里，需要点 **收回提交** 带回开发仓库后才能回传。

新建工作区可以从镜像分支 `origin/<基准>` 新建分支（基准会记录下来，回传时使用），也可以使用开发仓库已有的分支。分支的基准依次取：应用记录的基准、跟踪的上游 `origin/<分支>`、分支所在工作区记录的基准、配置的主线分支；回传导出时会把推断出的基准记录下来，回退到主线时给出警告。一个分支同时只能被一个工作区使用。删除工作区不会删除分支；有未提交修改或未收回提交时需要再次确认。

在应用外用 `git worktree add` 创建的工作树和 `ovnfs new` 创建的 checkout 也会列出，带「外部」标记。外部 git worktree 只能打开目录和终端，删除请使用 `git worktree remove`；外部 ovnfs checkout 还可以收回提交和刷新 `origin/*`。

![外网工作区：管理主工作树、ovnfs 写时复制工作区与 git worktree](docs/images/extranet-workspaces.png)

### 4. 外网 → 内网

1. 外网「回传导出」默认列出有新提交或尚有未收回提交的分支，勾选 **显示全部分支** 可查看其余本地分支。有未收回的 ovnfs 提交时点 **先收回**，再勾选分支并点 **导出回传包**。回传包只包含已进入开发仓库且镜像中没有的提交；回传序号由外网镜像统一分配。
2. 把回传包拷贝到内网传输目录。内网「回传」页选择包，点 **接收**。分支以 `review/<序号>/<原分支名>` 接收到工作仓库；缺少依赖时会自动从 GitLab 拉取一次。重复接收同一个包不会产生副作用。
3. 对每个分支可以 **快进本地分支**（分叉或检出目录有修改时拒绝），或 **推送…**。推送前会冻结计划并展示源提交、目标分支、远程地址、远程当前提交和将推送的提交；非快进推送需要额外勾选，并只以显式 lease 覆盖。推送后重新读取远程核实结果，无法核实时显示“结果未知”。
4. 处理完后点 **清理接收分支**，只删除 `review/` 分支，保留接收记录和本地分支。

回传导出和回传页中的分支名后都有复制按钮，可以把完整分支名复制到终端或 GitLab 中使用；分支名文字也可以手动选中。

![外网回传导出：核对未收回提交并导出回传包](docs/images/extranet-return-export.png)

![内网回传接收：隔离 review 分支并快进或推送到 GitLab](docs/images/intranet-returns.png)

![推送确认弹窗：核对目标分支、提交记录与非快进 lease 确认](docs/images/intranet-push-confirm.png)

### 操作、日志与取消

同一时间只运行一个修改操作，其他按钮会提示原因。窗口底部的日志面板显示执行的 Git 命令和输出；状态栏可以取消正在运行的操作。每个 Git 命令最长运行 30 分钟。

## 开发与验证

技术栈为 **Rust + Tauri v2 + React + TypeScript**，界面组件基于 Radix 原语在 `src/ui/` 本地维护，样式使用 Tailwind CSS v4，视觉基准为 `design/stitch/` 中的 Stitch 设计稿。前端调用的命令与类型由 tauri-specta 生成到 `src/bindings.ts`。项目约定见 [AGENTS.md](AGENTS.md)。

开发环境的搭建见[从源码运行](#从源码运行)。

提交前按改动范围执行：

```bash
pnpm test
pnpm build
pnpm check:version
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

修改 Rust commands 或其类型后，`cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` 会重新生成 `src/bindings.ts`；CI 检查生成结果与提交一致。ovnfs 相关测试在未安装 ovnfs 时跳过。模拟 IPC 的浏览器测试不能替代 Windows/macOS 原生应用验收。需求与已归档的变更记录在 `openspec/`：`openspec/specs/` 是当前各能力的规范，行为变更先在 `openspec/changes/` 中提出。

## 打包与发布

本地打包：

```bash
pnpm tauri build
```

发布前同步更新 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 和 `src-tauri/tauri.conf.json` 的应用版本，并创建 `docs/releases/v<版本>.md`。Release 标题自动写成 `v<版本> — <发布日期>`，正文从二级标题开始，章节遵循 [Release Notes 模板](https://githubstart.com/zh-Hans/guides/github-release-notes-template/)，不符合时停止发布（可用 `node scripts/check-release-notes.mjs v<版本>` 检查）。

推送 `v<版本>` 标签后，[GitHub Actions](.github/workflows/build.yml) 会在 Windows 和 macOS 上执行测试，再构建两种 Windows 安装包和 macOS Universal 安装包。带 `-` 的版本标签作为预发布。

发布流程校验安装包、更新归档、发布说明和下载文件的 SHA-256，全部通过后才公开 Release；上传或校验失败时保留草稿供重试。应用内更新通过 GitHub API 查询最新 Release，并按 `git-offline-sync_<version>_checksums.txt` 校验下载的文件；该文件列出其余文件的 SHA-256。

## 维护者

[@laplacesc](https://github.com/laplacesc)

## 贡献

提问和反馈问题请使用 [issues](https://github.com/laplacesc/git-offline-sync/issues)。接受 Pull Request。提交前请执行[开发与验证](#开发与验证)中列出的检查；行为变更先在 `openspec/changes/` 中提出。

## 许可证

[MIT](LICENSE) © laplacesc
