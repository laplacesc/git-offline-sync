# Tasks

## 1. 统一基准解析

- [x] 1.1 在 `src-tauri/src/core/extranet/workspace/mod.rs` 新增 `BaseSource { Recorded, Upstream, Workspace, Mainline }`（serde camelCase + specta `Type`）。用 `resolve_base` 替换 `base_of`：依次查记录的基准、指向 `origin` 的上游、所在工作区的基准（只看有 `base` 的记录工作区，按 `current_branch(r.path)` 匹配；多个工作区基准不一致时不采用）、主线。返回 `(String, BaseSource)`。验证：`cargo check --manifest-path src-tauri/Cargo.toml` 通过
- [x] 1.2 迁移 `base_of` 的全部调用方（`workspace/mod.rs:249`、`:290`、`:407`，`return_export.rs:131`、`:195`），删掉各自的 `unwrap_or(mainline)`。主工作树和“使用已有分支新建”遇到 `Mainline` 时仍按“无记录基准”处理。验证：`cargo check` 通过，并且 `rg "base_of" src-tauri/src` 没有结果
- [x] 1.3 在 `src-tauri/tests/workspace.rs` 补真实 Git 测试：在记录基准为 `release/1.2` 的 worktree 工作区里 `checkout -b feat-x` 并提交，工作区列表中 `feat-x` 的基准为 `release/1.2`；没有上游、也不在任何工作区中的分支，基准为主线。验证：`cargo test --manifest-path src-tauri/Cargo.toml --test workspace` 通过

## 2. 回传导出

- [x] 2.1 `ReturnBranch` 增加 `base_source: BaseSource`。`branches()` 计算所属工作区时，再按“记录工作区当前检出的分支”匹配。验证：2.4 的测试断言列表中的 `base`、`baseSource`、`workspace`
- [x] 2.2 `export()` 在发布成功后，对 `BaseSource::Workspace` 的分支写入 `branch.<b>.offlineSyncBase`；对 `Mainline` 的分支往 `warnings` 追加“<b> 未找到基准，已按主线 <mainline> 记录”。取消或失败时不写配置。验证：2.4 的测试
- [x] 2.3 运行 `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` 重新生成 `src/bindings.ts`。验证：`git diff src/bindings.ts` 包含 `BaseSource` 和 `baseSource`
- [x] 2.4 在 `src-tauri/tests/return_flow.rs` 补测试：工作区 `yong-hu-guan-li`（基准 `release/1.2`）中另建 `hotfix/x` 后导出，清单 `refs/heads/hotfix/x` 的基准为 `release/1.2`；导出后工作区切回原分支，再次列出时 `hotfix/x` 的基准仍为 `release/1.2`，`baseSource` 为 `recorded`；回退到主线的分支导出结果中带有提醒。验证：`cargo test --manifest-path src-tauri/Cargo.toml --test return_flow` 通过

## 3. 界面

- [x] 3.1 `src/features/returns/ReturnExport.tsx` 的基准列：`baseSource === "mainline"` 时用 warning 色，并加 `Tooltip`“未找到记录的基准、上游或所在工作区，按主线推断”。只用 `theme.css` 里的语义变量。验证：在 `tests/extranet.test.tsx` 补一条用例，断言回退分支显示警告提示
- [x] 3.2 验证：`pnpm test` 和 `pnpm build` 通过

## Workflow follow-up

- 在原生应用里复现 `hotfix/648383` 场景：回传导出页基准显示 `CT_REL`，所属工作区为 `yong-hu-guan-li`。
- 人工确认内网接收 `cloudtip-back-0006.bundle` 时，`hotfix/648383` 使用的基准。
- 审查通过后归档变更。
