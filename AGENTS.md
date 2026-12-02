# 项目开发约定

## 技术栈（强制）

本项目使用 **Rust + Tauri v2 + React + TypeScript**。

- Rust 负责 Git 执行、同步包协议、文件与状态持久化、锁、取消及恢复；业务正确性校验（序号判定、确认凭据、引用事务、推送计划）必须保留在核心层，界面只做展示和收集确认。
- Git 一律通过 `core::git::Git` 调用 Git CLI（参数数组、`GIT_TERMINAL_PROMPT=0`、超时与取消），不引入 libgit2/gitoxide。ovnfs 通过 `core::ovnfs` 调用 CLI，只使用 `new`/`ls`/`rm`，不使用 `land`/`apply`。
- Tauri 必须使用 v2。前后端只通过 tauri-specta 生成的 `src/bindings.ts` 通信；修改 commands 或其类型后运行 `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` 并提交生成结果，不手写 IPC 类型。
- 前端使用 React + TypeScript + Vite，服务端状态用 TanStack Query，跨组件的少量客户端状态用 `src/lib/store.ts`。
- 基础组件在 `src/ui/` 本地维护，基于 `radix-ui` 原语；不得新增其他组件库。图标使用 `lucide-react`。
- 样式使用 Tailwind CSS v4，颜色、字号、圆角只使用 `src/styles/theme.css` 中的语义变量；视觉基准为 `design/stitch/`（Stitch 项目与 token 表见其 README）。保留键盘操作、焦点管理与无障碍语义。
- 离线运行所需的字体、图标、样式及脚本必须随安装包提供，不依赖在线 CDN。

## 目录

- `src-tauri/src/core/`：`git/`（runner、refs、bundle、repo）、`package.rs`（v3 清单、冻结、原子发布）、`store.rs`、`config.rs`、`intranet/`（export、intake、push）、`extranet/`（mirror_import、dev_repo、workspace、return_export）、`ovnfs.rs`。
- `src-tauri/src/commands/`：Tauri commands，薄封装，修改类操作必须经过 `mutate`（单操作槽 + 事件）。
- `src/app/` 外壳与运行时，`src/features/<领域>/` 页面，`src/ui/` 基础组件。
- `openspec/` 记录需求与变更；行为变更先更新对应 spec。

## 文档与验证

- 同步业务规则与数据安全边界见 [README](README.md)。实现变更必须保留包校验、引用事务、推送确认、取消、冲突恢复和未提交修改保护。
- `docs/releases/` 是历史发布说明，保留当时事实，不作为当前组件选型或视觉规范。
- 实现变更按影响运行 `pnpm test`、`pnpm build` 及相关 Rust 测试（`src-tauri/tests/` 使用真实 Git 与本地裸仓库；ovnfs 测试在未安装时跳过）。模拟 IPC 的浏览器验证不能替代 Windows/macOS 原生应用验收。
