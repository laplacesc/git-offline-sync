# Proposal

## Why

用户在应用创建的工作区里用 `git checkout -b` 另建分支（例如在基准为 `CT_REL` 的 `yong-hu-guan-li` 工作区里建 `hotfix/648383`）时，新分支既没有记录的基准，也没有指向 `origin/*` 的上游。回传导出因此按规则退回主线 `CT_MAIN`，并把这个错误基准写进回传清单；而工作区页按工作区记录显示 `CT_REL`，两处结果互相矛盾。回退到主线时界面也没有任何提示，用户在导出后才可能发现。

## What Changes

- 「分支基准」规则在“上游”与“主线”之间增加一级：分支正检出在某个应用创建的工作区中时，使用该工作区记录的基准。
- 回传导出用推断出的基准生成清单，并把它写回分支的基准设置，之后工作区切回其他分支时，这个分支的基准保持不变。
- 回传分支列表标出基准的来源；基准是回退到主线得到的，列表以警告样式显示，导出结果中也会提醒。
- 回传分支列表的“所属工作区”也认出“工作区当前检出该分支”的情况，不再只按工作区记录的分支名匹配。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `dev-workspace`：「分支基准」规则增加“所在工作区的基准”一级，并规定回退到主线时要能被识别出来。
- `return-export`：清单基准使用新规则，导出时持久化推断的基准；列表显示基准来源，回退到主线时给出警告；所属工作区按当前检出分支识别。

## Impact

- `src-tauri/src/core/extranet/workspace/mod.rs`：`base_of` 的解析顺序，以及“分支当前所在工作区”的查找。
- `src-tauri/src/core/extranet/return_export.rs`：`ReturnBranch` 增加基准来源字段，修改导出时的基准持久化、警告和所属工作区判断。
- `src/bindings.ts`（重新生成）和 `src/features/returns/ReturnExport.tsx`：基准列的展示。
- `src-tauri/tests/return_flow.rs`：在工作区中另建分支后再导出的真实 Git 测试。
- 回传包格式不变；内网接收端不受影响。
