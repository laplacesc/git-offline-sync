# Spec Delta

## MODIFIED Requirements

### Requirement: 收回提交
对 ovnfs 工作区，系统 SHALL 提供“收回提交”，把 checkout 当前检出分支的提交写回开发仓库同名分支，不改动开发仓库当前检出的文件。checkout 处于分离 HEAD 时 MUST 拒绝收回并说明原因。开发仓库中的同名分支不是工作区分支的祖先时，MUST 拒绝并说明已分叉。工作区存在未提交修改时 SHALL 提示这些修改不会被收回。

#### Scenario: 收回新提交
- **WHEN** ovnfs 工作区在 `feature/login` 上新增 3 个提交，用户执行收回
- **THEN** 开发仓库的 `feature/login` 前进到工作区的最新提交，开发仓库工作树不变

#### Scenario: 开发仓库分支已分叉
- **WHEN** 开发仓库的 `feature/login` 有工作区中没有的提交
- **THEN** 系统拒绝收回，提示先在工作区中整合

#### Scenario: 分离 HEAD
- **WHEN** ovnfs 工作区的 checkout 没有检出任何分支，用户执行收回
- **THEN** 系统拒绝收回，提示先在 checkout 中切换到分支

#### Scenario: 收回前分支又被切换
- **WHEN** 工作区页显示将收回到 `feat-b`，用户确认前 checkout 已切换到其他分支
- **THEN** 系统拒绝收回，提示刷新后再试，开发仓库不变

## ADDED Requirements

### Requirement: 改名后收回更新工作区
ovnfs 工作区收回成功后，若 checkout 当前分支与工作区记录的分支不同，系统 SHALL 把记录的分支更新为当前分支，并把旧分支的基准分支设置带到新分支（新分支已有设置时保留）。收回前，工作区页 SHALL 显示收回的目标分支。

#### Scenario: 改名后收回
- **WHEN** 工作区记录的分支是 `feat-a`，用户在 checkout 中把它改名为 `feat-b` 并新增 1 个提交
- **THEN** 工作区页显示 1 个未收回提交和“将收回到 feat-b”；收回后开发仓库出现 `feat-b`，工作区记录的分支变为 `feat-b`，基准分支不变

### Requirement: 改名后清理开发仓库旧分支
改名后收回时，开发仓库中的旧分支 SHALL 在以下条件同时满足时，与新分支的更新在同一次引用事务中删除：旧分支的提交已包含在新分支中；旧分支未被主工作树或其他工作树检出；旧分支未被其他工作区或外部 checkout 使用；收回期间旧分支未被改动。任一条件不满足时 MUST 保留旧分支并在日志中说明原因，收回本身照常完成。

#### Scenario: 旧分支已包含在新分支中
- **WHEN** 开发仓库的 `feat-a` 是 checkout 中 `feat-b` 的祖先且无人使用，用户收回
- **THEN** 开发仓库中 `feat-b` 前进、`feat-a` 被删除，回传导出页不再列出 `feat-a`

#### Scenario: 旧分支有新分支没有的提交
- **WHEN** 开发仓库的 `feat-a` 有 `feat-b` 中没有的提交，用户收回
- **THEN** `feat-b` 照常更新，`feat-a` 保留，日志说明未删除的原因

#### Scenario: 旧分支正被检出
- **WHEN** 开发仓库主工作树当前检出 `feat-a`，用户收回改名后的 `feat-b`
- **THEN** `feat-b` 照常更新，`feat-a` 保留，日志说明它正被使用

### Requirement: ovnfs 工作区的分支占用
新建工作区检查分支占用时，系统 SHALL 把 ovnfs 工作区记录的分支和其 checkout 当前检出的分支都视为已占用，并指出占用的工作区。

#### Scenario: 分支被改名后的 ovnfs 工作区检出
- **WHEN** ovnfs 工作区记录的分支是 `feat-a`，其 checkout 当前检出 `feat-b`，用户以已有分支 `feat-b` 新建工作区
- **THEN** 系统拒绝创建并指出占用它的 ovnfs 工作区
