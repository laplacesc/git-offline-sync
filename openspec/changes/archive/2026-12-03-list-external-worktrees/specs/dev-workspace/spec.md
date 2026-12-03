# Spec Delta

## ADDED Requirements

### Requirement: 发现外部 git worktree
工作区页 SHALL 同时列出开发仓库登记、但不是应用创建的 git worktree，并标记为“外部”，以目录名作为名称。外部 worktree SHALL 显示目录、当前分支、基准分支、最新提交、未提交修改和相对基准的新提交数。已被 git 标记为可清理（目录丢失）的 worktree MUST NOT 显示。

#### Scenario: 命令行创建的 worktree
- **WHEN** 用户在应用外执行 `git worktree add ../xxx -b feature/xxx origin/CT_REL` 后打开工作区页
- **THEN** `xxx` 以“外部”标记出现在工作区列表中，显示分支 `feature/xxx`、基准 `CT_REL` 和相对 `origin/CT_REL` 的新提交数

#### Scenario: 应用创建的 worktree 不重复
- **WHEN** 某个 worktree 由应用以工作区方式创建
- **THEN** 它只作为该工作区显示一次，不另作为外部 worktree 显示

#### Scenario: 分离 HEAD
- **WHEN** 外部 worktree 没有检出任何分支
- **THEN** 它仍出现在列表中，分支显示为“未检出分支”，不显示基准和新提交数

#### Scenario: 目录已被删除
- **WHEN** 外部 worktree 的目录已被手动删除，git 将其标记为可清理
- **THEN** 它不出现在工作区列表中

### Requirement: 外部 worktree 的操作范围
外部 worktree SHALL 支持打开目录和在终端中打开，路径校验视其为本项目目录。应用 MUST NOT 删除外部 worktree，也不提供刷新基线或收回提交：它与开发仓库共享分支和引用。

#### Scenario: 打开外部 worktree
- **WHEN** 用户在外部 worktree 行选择“打开目录”或“在终端中打开”
- **THEN** 系统在文件管理器或所选终端中打开该 worktree 目录

#### Scenario: 不能删除
- **WHEN** 用户查看外部 worktree 的操作
- **THEN** 界面不提供删除；在应用外执行 `git worktree remove` 后，刷新列表时它消失

### Requirement: 外部 worktree 显示为回传分支的所属工作区
回传导出列出分支时，若分支正被外部 worktree 检出，所属工作区 SHALL 显示该 worktree 的名称。

#### Scenario: 回传导出显示来源
- **WHEN** `feature/xxx` 在外部 worktree `xxx` 中有新提交，用户打开回传导出页
- **THEN** `feature/xxx` 的所属工作区显示 `xxx`

### Requirement: 分支基准
系统确定分支基准时 SHALL 依次使用：新建工作区时记录的基准；分支上游为 `origin/<分支>` 时的该分支；配置的主线分支。工作区列表、使用已有分支新建工作区和回传清单中每个分支的基准 MUST 使用同一规则。

#### Scenario: 记录的基准优先
- **WHEN** `hotfix/x` 由应用以基准 `release/1.2` 新建，之后被设置了其他上游
- **THEN** 其基准仍为 `release/1.2`

#### Scenario: 使用上游作为基准
- **WHEN** 分支 `feature/xxx` 没有记录的基准，其上游为 `origin/CT_REL`
- **THEN** 工作区列表与回传清单中 `feature/xxx` 的基准均为 `CT_REL`

#### Scenario: 回退到主线
- **WHEN** 分支既没有记录的基准，也没有指向 `origin/*` 的上游
- **THEN** 其基准为配置的主线分支
