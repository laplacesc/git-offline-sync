# Spec Delta

## MODIFIED Requirements

### Requirement: 记录分支基准
回传清单中的每个分支 SHALL 记录基准分支，基准按 `dev-workspace` 的「分支基准」规则确定：新建工作区时记录的基准；分支上游为 `origin/<分支>` 时的该分支；配置的主线分支。清单项目身份 MUST 来自外网镜像记录。

#### Scenario: 基于发布分支开发
- **WHEN** `hotfix/x` 创建时选择基准 `release/1.2`
- **THEN** 回传清单中 `refs/heads/hotfix/x` 的基准为 `release/1.2`

#### Scenario: 应用外创建的跟踪分支
- **WHEN** 分支 `feature/xxx` 没有记录的基准，其上游为 `origin/CT_REL`
- **THEN** 回传清单中 `refs/heads/feature/xxx` 的基准为 `CT_REL`
