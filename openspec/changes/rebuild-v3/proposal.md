# Proposal

## Why

v2 经过 21 个补丁版本，核心同步链路之外堆积了 Patch 格式、内网分支管理、旧包兼容、序号接续等分支逻辑（Rust 核心约 6K 行，其中 `sync.rs` 2175 行），界面也围绕这些功能层层叠加。外网开发需要并行开发多个分支，而 v2 只能在内网侧做零散的分支/worktree 管理。现在一次性放弃 v2 兼容，把产品收敛到“Git Bundle 离线同步 + 外网工作区”这一条主线，并重做界面。

## What Changes

- **BREAKING** 采用 v3 包格式与 v3 同步记录，不读取 v2 的清单、镜像状态和应用配置；两端需同时升级，从一个新的全量包重新开始。
- **BREAKING** 删除 Patch 格式的导出、导入、冲突继续/中止恢复；回传只使用 Bundle。
- **BREAKING** 删除内网端的分支管理：新建分支/worktree、rebase、删除本地分支、“相对基准”统计。
- **BREAKING** 外网只支持一个开发仓库；多个并行开发通过“工作区”实现。
- **BREAKING** 删除“接续旧序号”：内网同步记录丢失后一律开始新的序号组并导出全量包，外网确认后切换。
- 删除旧包、无序号组记录、未记录基准分支时的兼容与推断规则；删除发布分支列表、分支前缀警告、按仓库写入提交身份。
- 新增外网工作区：基于开发仓库创建、刷新、收回提交和安全删除，支持 git worktree 与 ovnfs checkout 两种后端；ovnfs 只在外网可选，内网不依赖它。
- 回传接收统一进入独立接收分支，再由用户快进本地分支或经推送确认直接推送。
- 包清单新增载荷 SHA-256，导入前校验传输介质上的文件完整性。
- 保留并重写：GitLab 镜像、全量/增量导出、按序导入与序号组确认、开发仓库同步、回传导出、推送确认（显式 lease）、锁、取消、原子写、导出恢复、日志脱敏、应用内自动更新。
- 前后端原地重写：Rust 核心按领域重组，IPC 类型由 Rust 生成；前端用 Stitch 重新设计，组件层改为 Radix 基础组件加项目自有样式，不再受 shadcn/ui 约束；同步改写 `AGENTS.md` 与 `README.md`。

## Capabilities

### New Capabilities

- `sync-package`: v3 包清单、文件命名、项目身份、载荷校验与原子发布，三类包（全量、增量、回传）共用。
- `intranet-export`: 内网从 GitLab 建立并刷新镜像，按序号组导出全量或增量更新包，以及同步记录丢失后的新序号组规则。
- `extranet-import`: 外网把更新包按序导入镜像，跳号与新序号组的确认，以及开发仓库从镜像同步。
- `dev-workspace`: 外网基于开发仓库管理并行工作区（git worktree 或 ovnfs checkout）的创建、列出、刷新基线、收回提交与删除。
- `return-export`: 外网从开发仓库选择分支导出回传 Bundle，携带每个分支的基准。
- `return-intake`: 内网导入回传包到独立接收分支，幂等识别，快进本地分支与清理。
- `push-confirmation`: 内网把接收或本地分支推送到 GitLab 前的冻结计划、确认与显式 lease 执行。
- `operation-safety`: 跨流程的并发锁、取消与超时、未提交修改保护、引用事务、命令日志与凭据脱敏。
- `app-shell`: 同步项目配置、角色、环境检测（Git、ovnfs）、设置、主题、离线资源与界面结构。
- `app-update`: 应用内检查、下载、校验并安装新版本。

### Modified Capabilities

（无：项目此前没有主 spec。）

## Impact

- 代码：`src-tauri/src/**`、`src-tauri/tests/**`、`src/**`、`tests/**` 全部重写；`src-tauri/capabilities/*.json`、`tauri*.conf.json` 调整（去掉 Windows 自绘标题栏权限）。
- 依赖：Rust 新增 `specta`/`tauri-specta`、`sha2`；前端移除 shadcn 约定，保留 Radix，新增 `@tanstack/react-query`；字体与图标继续本地打包。
- 外部工具：外网可选依赖 ovnfs（检测不到时只提供 git worktree）。
- 数据：v2 的 `offline-sync/state.json`、应用配置和已导出的包在 v3 中不可用；版本号升至 3.0.0。
- 文档与发布：重写 `README.md`、`AGENTS.md`，新增 `docs/releases/v3.0.0.md`；`.github/workflows/build.yml` 与 `scripts/` 按新结构调整，更新渠道（`latest.json`）保持不变。
