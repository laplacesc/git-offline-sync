# dev-workspace Specification

## Purpose
TBD - 由归档变更 fix-workspace-discovery 创建。归档后更新 Purpose。

## Requirements

### Requirement: 发现外部 ovnfs checkout
ovnfs 可用时，工作区页 SHALL 同时列出源目录为本项目开发仓库、但不是由应用创建的 ovnfs checkout，并标记为“外部”。外部 checkout SHALL 显示名称、目录、当前分支、最新提交、未提交修改、相对主线的新提交数、未收回的提交数和是否分叉。ovnfs 不可用时不显示外部 checkout。

#### Scenario: 命令行创建的 checkout
- **WHEN** 用户在应用外执行 `ovnfs new <开发仓库>` 后打开工作区页
- **THEN** 该 checkout 以“外部”标记出现在工作区列表中，显示其当前分支和未提交修改

#### Scenario: 其他仓库的 checkout
- **WHEN** 某个 ovnfs checkout 的源目录不是本项目的开发仓库
- **THEN** 它不出现在本项目的工作区列表中

#### Scenario: 应用创建的 checkout 不重复
- **WHEN** 某个 ovnfs checkout 由应用以工作区方式创建
- **THEN** 它只作为该工作区显示一次，不另作为外部 checkout 显示

### Requirement: 外部 checkout 的操作范围
外部 checkout SHALL 支持收回提交与刷新基线，规则与 ovnfs 工作区相同，收回目标为开发仓库中与 checkout 当前分支同名的分支。checkout 处于分离 HEAD 时 MUST 拒绝收回并说明原因。应用 MUST NOT 删除外部 checkout，也不提供清理记录。

#### Scenario: 收回外部 checkout 的提交
- **WHEN** 外部 checkout 在 `feature/a` 上新增 2 个提交，用户执行收回
- **THEN** 开发仓库的 `feature/a` 前进到 checkout 的最新提交，开发仓库工作树不变

#### Scenario: 分离 HEAD
- **WHEN** 外部 checkout 没有检出任何分支，用户执行收回
- **THEN** 系统拒绝收回，提示先在 checkout 中切换到分支

#### Scenario: 不能删除
- **WHEN** 用户查看外部 checkout 的操作
- **THEN** 界面不提供删除；在应用外删除该 checkout 后，刷新列表时它消失

### Requirement: 外部 checkout 参与分支占用与回传标记
新建工作区检查分支占用时，系统 SHALL 把外部 checkout 当前检出的分支视为已占用并指出占用的 checkout。回传导出 SHALL 把外部 checkout 中尚未收回的提交与 ovnfs 工作区同样标记为“未收回”。

#### Scenario: 分支被外部 checkout 检出
- **WHEN** 用户以已有分支 `feature/a` 新建工作区，而 `feature/a` 正被一个外部 checkout 检出
- **THEN** 系统拒绝创建并指出占用它的外部 checkout

#### Scenario: 回传导出提示未收回
- **WHEN** 外部 checkout 的 `feature/a` 有开发仓库中没有的提交，用户打开回传导出页
- **THEN** `feature/a` 标记为有未收回提交，并提供“先收回”
