## MODIFIED Requirements

### Requirement: 分支基准
系统确定分支基准时 SHALL 依次使用：新建工作区时记录的基准；分支上游为 `origin/<分支>` 时的该分支；分支正检出在某个应用创建的工作区中时，该工作区记录的基准；配置的主线分支。工作区列表、使用已有分支新建工作区和回传清单中每个分支的基准 MUST 使用同一规则，并 SHALL 能区分基准是否回退到主线。

#### Scenario: 记录的基准优先
- **WHEN** `hotfix/x` 由应用以基准 `release/1.2` 新建，之后被设置了其他上游
- **THEN** 其基准仍为 `release/1.2`

#### Scenario: 使用上游作为基准
- **WHEN** 分支 `feature/xxx` 没有记录的基准，其上游为 `origin/CT_REL`
- **THEN** 工作区列表与回传清单中 `feature/xxx` 的基准均为 `CT_REL`

#### Scenario: 使用所在工作区的基准
- **WHEN** 工作区 `yong-hu-guan-li` 记录的基准为 `CT_REL`，用户在其中执行 `git checkout -b hotfix/648383`，该分支没有记录的基准，也没有上游
- **THEN** 工作区列表与回传清单中 `hotfix/648383` 的基准均为 `CT_REL`

#### Scenario: 回退到主线
- **WHEN** 分支既没有记录的基准，也没有指向 `origin/*` 的上游，且没有检出在任何记录了基准的工作区中
- **THEN** 其基准为配置的主线分支，并标记为回退得到
