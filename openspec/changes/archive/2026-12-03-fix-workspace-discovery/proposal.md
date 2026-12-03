# Proposal

## Why

v3.0.0 在外网工作区页和外壳上有以下问题：

- 点击“在文件管理器中打开”打开目录时报错。前端直接调用 opener 插件的 `openPath`，但应用权限只授予了打开链接和在目录中定位文件，没有打开任意路径的权限。
- 在应用外用 `ovnfs new <开发仓库>` 打开的 checkout（例如由命令行或其他工具创建）不显示。工作区列表只读取应用自己的工作区记录，`ovnfs ls` 只用来判断已记录的 checkout 是否失效。用户在这些 checkout 里提交的代码无法从应用收回，回传导出也看不到它们。
- 日志面板在浅色主题下仍是深色背景，不随当前主题变化。
- “在终端中打开”固定使用系统自带终端（macOS 为 Terminal，Windows 为 Windows Terminal 或命令提示符），使用其他终端的用户无法改用自己的终端。

## What Changes

- 打开目录与定位文件改由核心层执行，只允许打开当前项目配置的目录（传输目录、镜像目录、开发仓库、工作区根目录、内网工作仓库）及其中的文件，以及当前工作区列表中的目录；不放开前端的任意路径打开权限。“在终端中打开”使用同一套路径限制。
- 工作区列表增加“外部 checkout”：`ovnfs ls` 中源目录为本项目开发仓库、且不是应用创建的 checkout，以“外部”标记显示，展示与 ovnfs 工作区相同的状态（当前分支、未提交修改、最新提交、未收回提交数、是否分叉）。
- 外部 checkout 支持“收回提交”（把 checkout 当前分支写回开发仓库同名分支，规则与 ovnfs 工作区相同）和“刷新基线”；不支持删除，应用不调用 `ovnfs rm` 处理外部 checkout。
- 新建工作区的分支占用检查、回传导出的“未收回”标记同时考虑外部 checkout。
- 日志面板跟随当前主题：浅色主题使用浅色背景与深色文字，深色主题保持现状。
- 设置中新增“终端”选项：系统默认、本机检测到的常用终端，或自定义终端程序；“在终端中打开”使用所选终端。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

以下能力由尚未归档的变更 `rebuild-v3` 引入，`openspec/specs/` 中还没有主规范；本变更以 ADDED 需求补充它们：

- `dev-workspace`: 工作区列表纳入外部 ovnfs checkout，以及外部 checkout 的收回、刷新和不可删除规则。
- `app-shell`: 打开项目目录与文件的路径范围限制；日志面板跟随主题；终端选择。

## Impact

- Rust：`src-tauri/src/core/extranet/workspace/`（列表、收回、刷新、占用检查）、`src-tauri/src/core/ovnfs.rs`（解析 `ls` 的 `git` 字段）、`src-tauri/src/core/extranet/return_export.rs`（未收回标记）、`src-tauri/src/core/config.rs`（`AppConfig.terminal` 及校验）、`src-tauri/src/commands/`（新增打开路径命令与终端选项命令，工作区命令改用工作区引用，`open_terminal` 加路径限制并使用所选终端）。
- IPC：`src/bindings.ts` 重新生成；`WorkspaceStatus` 增加外部标记与引用，工作区命令参数变化；`AppConfig` 增加 `terminal`。
- 前端：`src/features/shared.tsx`（`revealPath` 改调命令）、`src/features/workspaces/Workspaces.tsx`（外部标记与可用操作）及相关调用点；`src/styles/theme.css`（浅色日志 token）、`src/app/LogPanel.tsx`；`src/features/settings/SettingsPage.tsx`（终端选择）。
- 设计基准：`design/stitch/README.md` 的日志 token 表。
- 权限：`src-tauri/capabilities/default.json` 保持不授予 `opener:allow-open-path`。
- 测试：`src-tauri/tests/workspace.rs`（真实 ovnfs，未安装时跳过）、命令路径限制与终端配置单元测试、`tests/` 前端测试。
