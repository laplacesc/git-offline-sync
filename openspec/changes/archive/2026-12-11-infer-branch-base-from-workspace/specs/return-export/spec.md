## MODIFIED Requirements

### Requirement: 选择分支
回传面板 SHALL 列出开发仓库中相对 `origin/*` 有新提交的本地分支，显示提交数、基准分支和所属工作区；用户可多选。未选择分支时 MUST NOT 允许导出。基准回退到主线的分支 SHALL 以警告样式显示基准并说明原因。分支正检出在某个工作区中时，所属工作区 SHALL 显示该工作区，即使工作区记录的分支是另一个。

#### Scenario: 列出可回传分支
- **WHEN** 用户在 `feature/a` 上有 2 个新提交，`feature/b` 没有新提交
- **THEN** 列表默认只显示 `feature/a`，可切换显示全部本地分支

#### Scenario: 工作区中另建的分支
- **WHEN** 用户在记录分支为 `yong-hu-guan-li`、基准为 `CT_REL` 的工作区中执行 `git checkout -b hotfix/648383` 并提交
- **THEN** 列表中 `hotfix/648383` 的基准为 `CT_REL`，所属工作区为 `yong-hu-guan-li`

#### Scenario: 基准回退到主线
- **WHEN** 分支 `feature/c` 没有记录的基准、没有上游，也不在任何工作区中
- **THEN** 列表中其基准显示为主线分支并带警告标记，提示基准是按主线推断的

### Requirement: 记录分支基准
回传清单中的每个分支 SHALL 记录基准分支，基准按 `dev-workspace` 的「分支基准」规则确定。基准来自所在工作区时，导出成功后系统 SHALL 把它保存为该分支记录的基准，使之后的列表和导出不再依赖该分支是否仍被检出。基准回退到主线时，导出结果 SHALL 包含提醒。清单项目身份 MUST 来自外网镜像记录。

#### Scenario: 基于发布分支开发
- **WHEN** `hotfix/x` 创建时选择基准 `release/1.2`
- **THEN** 回传清单中 `refs/heads/hotfix/x` 的基准为 `release/1.2`

#### Scenario: 应用外创建的跟踪分支
- **WHEN** 分支 `feature/xxx` 没有记录的基准，其上游为 `origin/CT_REL`
- **THEN** 回传清单中 `refs/heads/feature/xxx` 的基准为 `CT_REL`

#### Scenario: 导出后保存推断的基准
- **WHEN** `hotfix/648383` 的基准来自工作区 `yong-hu-guan-li`（`CT_REL`），导出成功后用户在该工作区切回 `yong-hu-guan-li`
- **THEN** 回传清单中 `refs/heads/hotfix/648383` 的基准为 `CT_REL`，之后列表中它的基准仍为 `CT_REL`

#### Scenario: 回退到主线时提醒
- **WHEN** 导出的分支 `feature/c` 的基准回退到主线 `CT_MAIN`
- **THEN** 导出成功，结果中提醒“feature/c 未找到基准，已按主线 CT_MAIN 记录”
