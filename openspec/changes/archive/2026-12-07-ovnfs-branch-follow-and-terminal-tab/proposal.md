# Proposal

## Why

在应用创建的 ovnfs 工作区里改了分支名（如 `git branch -m feat-a feat-b`）后，收回仍按创建时记录的分支查找提交，结果“未收回”显示为 0、收回按钮不可用，新提交无法回到开发仓库。另外，“在终端中打开”对 Tern、WezTerm 总是新开窗口，已经开着终端时会多出一堆窗口。

## What Changes

- ovnfs 工作区的收回目标改为 checkout **当前检出的分支**，与外部 checkout 一致；分离 HEAD 时拒绝收回。
- 收回成功后，如果当前分支与记录的分支不同：
  - 更新工作区记录的分支，并把基准分支配置迁到新分支；
  - 开发仓库中的旧分支在安全时（已被新分支包含、未被任何工作树或工作区占用、期间未被改动）与新分支的更新在同一引用事务里删除；不安全时保留并在日志中说明原因。
- 新建工作区检查分支占用时，ovnfs 工作区记录的分支和当前检出的分支都视为已占用。
- 工作区页在分支与记录不一致时显示“将收回到 X”，收回请求带上当前分支，确认后分支又变化则拒绝。
- “在终端中打开”：Tern 与 WezTerm 先尝试在已打开的窗口中新建标签页，失败时退回现有的新开窗口方式。其他终端不变。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `dev-workspace`: “收回提交”改为跟随 checkout 当前分支，并在分支改名后更新记录、按条件删除旧分支；新增 ovnfs 工作区参与分支占用的规则。
- `app-shell`: “选择终端”新增 Tern、WezTerm 在已打开窗口中新建标签页的行为。

## Impact

- Rust：`src-tauri/src/core/extranet/workspace/ovnfs.rs`（`Target::recorded`、`harvest`）、`src-tauri/src/core/extranet/workspace/mod.rs`（`harvest`、`occupant`、`list`、`ovnfs_targets`）、`src-tauri/src/core/terminal.rs`（`Launch` 与 `open`）。
- 前端：`src/features/workspaces/Workspaces.tsx`（提示文案、`expected_branch`）。回传导出通过 `ovnfs_targets` 自动跟随，无需改动。
- IPC 类型不变，预计无需重新生成 `src/bindings.ts`；若有变化则按约定重新导出。
- 测试：`src-tauri/tests/` 增加 ovnfs 改名收回场景（未安装 ovnfs 时跳过）；`terminal.rs` 单元测试覆盖新的启动参数。
