# Tasks

## 1. 收回跟随 checkout 当前分支

- [x] 1.1 `src-tauri/src/core/extranet/workspace/ovnfs.rs`：`Target::recorded` 改为接收 `g`，`branch` 取 `repo::current_branch`，新增 `recorded_branch`；更新 `workspace/mod.rs` 中 `list`、`ovnfs_targets`、`ovnfs_target` 三个调用方。验证：`cargo test --manifest-path src-tauri/Cargo.toml` 编译通过且现有测试全部通过
- [x] 1.2 `src-tauri/tests/workspace.rs` 增加场景：ovnfs 工作区在 checkout 中把 `feat-a` 改名为 `feat-b` 并提交 1 次，列表显示 `unharvested == 1`、`current_branch == feat-b`；分离 HEAD 时收回被拒绝。验证：安装 ovnfs 的机器上该测试通过，未安装时跳过

## 2. 收回后更新记录与清理旧分支

- [x] 2.1 `ovnfs::harvest` 增加 `retire` 参数：校验旧分支提交是新提交的祖先、`refs::branch_heads` 无占用后，把删除旧分支的 CAS `RefUpdate` 和新分支更新放进同一次 `refs::apply`；`HarvestOutcome` 增加 `retired`、`kept_reason`；提交数为 0 的提前返回路径同样处理。验证：1.2 的测试扩展为收回后开发仓库有 `feat-b`、没有 `feat-a`
- [x] 2.2 `workspace::harvest`：分支改名时用占用检查（排除当前工作区）决定是否传入 `retire`；成功后更新 `Record.branch` 并保存，迁移 `branch.<b>.offlineSyncBase`，日志写明删除或保留旧分支及原因。验证：测试断言记录的分支为 `feat-b`、基准分支配置已迁移
- [x] 2.3 增加保留旧分支的测试：旧分支有新分支没有的提交、主工作树检出了旧分支，两种情况下 `feat-b` 都照常更新，`feat-a` 保留，`kept_reason` 非空。验证：测试通过
- [x] 2.4 若 `HarvestOutcome` 字段变化影响 IPC，运行 `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` 并提交 `src/bindings.ts`。验证：`git diff src/bindings.ts` 与字段变化一致，`pnpm build` 通过

## 3. 分支占用

- [x] 3.1 `workspace/mod.rs` 的 `occupant`：ovnfs 记录的分支或其 checkout 当前分支任一匹配即视为占用。验证：测试中以已有分支 `feat-b` 新建工作区被拒绝，错误中指出改名后的 ovnfs 工作区

## 4. 工作区页提示

- [x] 4.1 `src/features/workspaces/Workspaces.tsx`：分支不一致时提示改为“将收回到 {currentBranch}（记录的分支：{branch}）”；收回调用传 `currentBranch` 作为 `expected_branch`；收回结果提示中说明旧分支被删除或保留的原因。验证：`pnpm test`、`pnpm build` 通过，浏览器模拟 IPC 中看到新提示

## 5. 终端在已打开的窗口中新建标签页

- [x] 5.1 `src-tauri/src/core/terminal.rs`：`Launch` 增加 `tab`；Tern 预设为 `tern new tab --cwd DIR`，WezTerm 预设为 `wezterm cli spawn --cwd DIR`；`open` 先执行 `tab`（最多等待 5 秒，超时 kill），失败时退回原启动方式，两者都失败才报错。更新 `mac_presets_build_launch_arguments` 测试断言 `tab` 参数。验证：`cargo test --manifest-path src-tauri/Cargo.toml terminal` 通过
- [x] 5.2 本机手动验证：Tern 运行中时打开工作区终端，是在现有窗口中新增标签页；退出 Tern 后再打开会启动 Tern 并打开窗口；确认窗口会到前台，如果不会，按 design 的风险条目补一次激活后再验证。验证：记录观察结果

## 6. 集成检查

- [x] 6.1 运行 `pnpm test`、`pnpm build`、`cargo test --manifest-path src-tauri/Cargo.toml`，并运行 `openspec-cn validate ovnfs-branch-follow-and-terminal-tab --strict`。验证：全部通过
- [x] 6.2 macOS 原生应用验收：真实 ovnfs 工作区改名、提交、收回，回传导出页只列出 `feat-b`。验证：记录观察结果
