# Proposal

## Why

工作区页只列出应用创建的 worktree 和外部 ovnfs checkout。用户在命令行用 `git worktree add` 建的工作树（`git worktree list` 中可见）在应用里看不到，也无法从应用打开。这类分支没有应用记录的基准，工作区页和回传导出都按主线统计提交数；分支实际从其他分支拉出时，统计结果会偏大。

## What Changes

- 工作区页列出开发仓库登记、但不是应用创建的 git worktree，并标记为“外部”。显示名称（目录名）、目录、当前分支、基准、最新提交、未提交修改和相对基准的新提交数。
- 外部 worktree 可以打开目录和终端，不能在应用中删除；删除继续使用 `git worktree remove`。分离 HEAD 的外部 worktree 显示为“未检出分支”；目录已丢失（prunable）的不显示。
- 分支基准的取值顺序改为：应用记录的基准 → 分支上游为 `origin/<分支>` 时取该分支 → 配置的主线。该规则同时用于工作区列表、新建工作区（使用已有分支）和回传导出清单中的 `base`。
- 回传导出的“所属工作区”显示外部 worktree 的名称，不再统一显示“开发仓库”。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `dev-workspace`：新增外部 git worktree 的发现与操作范围，以及分支基准的确定规则（同时约束回传导出清单的 `base`）。

## Impact

- Rust：`src-tauri/src/core/extranet/workspace/mod.rs`（`list`、`dirs`、`base_of`、`WorkspaceStatus`），`src-tauri/src/core/extranet/return_export.rs`（所属工作区名称、基准）。
- IPC：`WorkspaceStatus` 可能新增字段，需要重新生成 `src/bindings.ts`。
- 前端：`src/features/workspaces/Workspaces.tsx`（外部 worktree 行、列表 key、可用操作）。
- 规范：`rebuild-v3` 尚未归档，其 `return-export` 规范中“记录分支基准”要求未记录基准时使用主线，与本变更不一致。归档前需要处理，详见 design.md。
- 测试：`src-tauri/tests/workspace.rs`、`src-tauri/tests/return_flow.rs` 或 `e2e.rs`、`tests/workspaces.test.tsx`。
