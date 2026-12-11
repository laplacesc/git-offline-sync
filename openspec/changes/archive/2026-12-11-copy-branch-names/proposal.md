# Proposal

## Why

用户经常要把回传分支名拿到终端或 GitLab 里用（如 `git checkout hotfix/648383`、`review/7/feature/a`），但应用全局禁用了文字选择，外网回传导出和内网回传导入的分支名列都无法复制，只能手抄，容易抄错。

## What Changes

- 外网回传导出的“分支”列、内网回传导入的“原分支名”“接收分支”列、回传包内容预览的“分支”列，在分支名后各加一个复制按钮，点击后把完整分支名写入剪贴板并提示结果。
- 这些分支名文字改为可选中，用户也可以手动选中其中一部分。
- 不采用“点击文字直接复制”：回传导出的行带勾选框，点文字容易被误当作选中行；而且显式按钮可被发现，键盘也能直接操作。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `return-export`：分支列表的分支名可复制。
- `return-intake`：接收记录与包预览中的分支名可复制。

## Impact

- `src/ui/index.tsx`：新增共用的 `CopyButton`。
- `src/features/returns/ReturnExport.tsx`、`src/features/intranet/IntranetReturns.tsx`：在分支名后接入复制按钮，分支名文字加 `.selectable`。
- `tests/extranet.test.tsx`、`tests/intranet.test.tsx`：复制行为测试。
- 不涉及后端、IPC 或包格式。
