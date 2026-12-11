# Tasks

## 1. 共用组件

- [x] 1.1 在 `src/ui/index.tsx` 新增 `CopyButton({ text, label })`：小号 ghost 按钮，图标用 `lucide-react` 的 `Copy`，`aria-label` 为“复制 <label>”。点击时 `stopPropagation`，调用 `navigator.clipboard.writeText`；成功后图标短暂切换为 `Check`，并调用 `toast("success", "已复制分支名")`；失败时调用 `toast("error", "无法复制", errorText(e))`，沿用 `Workspaces.tsx:97` 的写法。行未悬停时按钮调淡（`opacity`），不隐藏；`focus-visible` 时完全显示。验证：在 `tests/ui.test.tsx` 补用例，点击后断言 `clipboard.writeText` 收到完整文本、出现成功提示；`writeText` 拒绝时出现“无法复制”

## 2. 接入页面

- [x] 2.1 `src/features/returns/ReturnExport.tsx` 的“分支”列改为 `<span className="selectable">{b.branch}</span><CopyButton …/>`。验证：在 `tests/extranet.test.tsx` 补用例，点击复制按钮后剪贴板收到 `hotfix/…`，该行勾选框状态不变
- [x] 2.2 `src/features/intranet/IntranetReturns.tsx`：“原分支名”（`item.source`）、“接收分支”（`item.local`，只在 `reviewExists` 时显示按钮）和包预览“分支”列接入 `CopyButton`，文字加 `.selectable`。验证：在 `tests/intranet.test.tsx` 补用例，复制接收分支得到 `review/<序号>/<分支>`；接收分支已清理时不渲染复制按钮

## 3. 集成检查

- [x] 3.1 验证：`pnpm test` 和 `pnpm build` 通过

## Workflow follow-up

- 在 macOS 原生应用中确认剪贴板写入可用（WebView 权限），并用键盘 Tab + Enter 走一遍复制操作。
- 审查通过后归档变更。
