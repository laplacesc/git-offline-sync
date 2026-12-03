# Tasks

## 1. 分支基准规则

- [x] 1.1 在 `src-tauri/src/core/extranet/workspace/mod.rs` 中扩展 `base_of`：依次取记录基准，再取 `remote=origin` 且 `merge=refs/heads/*` 的上游，否则返回 `None`。“使用已有分支”新建工作区时，把结果写入 `offlineSyncBase`。验证：`src-tauri/tests/workspace.rs` 新增用例覆盖三种来源（记录优先、上游、回退主线；上游为非 origin 或 `remote=.` 时回退）。
- [x] 1.2 回传导出统一使用新的 `base_of`。验证：`src-tauri/tests/return_flow.rs` 新增用例，确认上游为 `origin/CT_REL` 的分支在回传清单中的 `base` 为 `CT_REL`，且内网 `intake` 接收成功。

## 2. 外部 worktree 发现

- [x] 2.1 新增 `external_worktrees(g, dev, records)`（排除主工作树、bare、prunable，以及与记录同路径的 worktree），并在 `list()` 中输出 `kind: External`、`backend: Worktree`、名称取目录名的行；分离 HEAD 时 `branch` 为空。验证：`src-tauri/tests/workspace.rs` 覆盖命令行创建的外部 worktree 出现一次并带有基准与新提交数、应用创建的不重复、分离 HEAD 时仍列出、删除目录并 prunable 后消失。
- [x] 2.2 `dirs()` 追加外部 worktree 路径。验证：Rust 测试确认 `paths::check` 允许外部 worktree 目录，并仍然拒绝其他目录。
- [x] 2.3 `return_export::branches` 为外部 worktree 检出的分支显示目录名作为所属工作区，不提供 `harvest_target`。验证：`src-tauri/tests/workspace.rs` 或 `return_flow.rs` 断言 `workspace == Some("xxx")` 且 `harvest_target == None`。
- [x] 2.4 运行 `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings`，提交 `src/bindings.ts`。验证：若只是数据变化而类型未变，生成结果应无差异。

## 3. 前端

- [x] 3.1 修改 `src/features/workspaces/Workspaces.tsx`：列表 key 改为基于路径；外部徽标提示按后端区分（worktree 显示“删除请使用 git worktree remove”）；分离 HEAD 显示“未检出分支”；外部 worktree 不显示收回、刷新和删除。验证：`tests/workspaces.test.tsx` 新增用例，确认外部 worktree 行有“外部”徽标，菜单中没有删除、刷新和收回，打开目录调用 `open_path`。

## 4. 文档与集成

- [x] 4.1 新增 `docs/releases/` 下的下一版本发布说明，写明外部 git worktree 的显示规则，以及基准改为优先取上游（回传包的 `base` 可能与以前不同）；同步更新 README 的工作区小节。验证：文档描述与规范场景一致。
- [x] 4.2 运行 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、相关 Rust 测试、`pnpm test`、`pnpm build`。验证：全部通过。
- [x] 4.3 在云瞻开发仓库 `/Users/jxwu/Dev/Projects/cloudtip` 中原生验证：`222`、`xxx` 以“外部”显示，基准为 `CT_REL`，可以打开目录和终端；`111` 只显示一次。

## Workflow follow-up

- 本变更归档前，先归档 `rebuild-v3`，再处理 `return-export` 主规范中“未记录时为配置的主线分支”的表述（补 MODIFIED delta，或改为引用 `dev-workspace` 的“分支基准”）。
- 补全 `openspec/specs/dev-workspace/spec.md` 中仍为 TBD 的 Purpose。
