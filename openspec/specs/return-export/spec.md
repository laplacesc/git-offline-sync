# return-export Specification

## Purpose

外网端从开发仓库选择一个或多个本地分支，导出内网尚未包含的提交为回传 Bundle，并在清单中带上每个分支的基准分支。

## Requirements

### Requirement: 回传来源是开发仓库
回传包 SHALL 只从开发仓库的本地分支生成。ovnfs 工作区中尚未收回到开发仓库的提交 MUST NOT 被导出；界面 SHALL 在分支列表中标出这类分支并提供“先收回”。

#### Scenario: ovnfs 工作区有未收回提交
- **WHEN** 用户选择的分支对应一个有未收回提交的 ovnfs 工作区
- **THEN** 系统提示这些提交不会被导出，并提供“收回后导出”

### Requirement: 选择分支
回传面板 SHALL 列出开发仓库中相对 `origin/*` 有新提交的本地分支，显示提交数、基准分支和所属工作区；用户可多选。未选择分支时 MUST NOT 允许导出。

#### Scenario: 列出可回传分支
- **WHEN** 用户在 `feature/a` 上有 2 个新提交，`feature/b` 没有新提交
- **THEN** 列表默认只显示 `feature/a`，可切换显示全部本地分支

### Requirement: 只打包内网没有的提交
回传 Bundle SHALL 包含所选分支，且排除开发仓库中全部 `origin/*` 可达的对象。所选分支都没有新提交时，系统 MUST NOT 生成包或推进回传序号。

#### Scenario: 没有新提交
- **WHEN** 所选分支都已包含在 `origin/*` 中
- **THEN** 系统提示“没有内网尚未包含的新提交”，不生成文件

### Requirement: 记录分支基准
回传清单中的每个分支 SHALL 记录基准分支，基准按 `dev-workspace` 的「分支基准」规则确定：新建工作区时记录的基准；分支上游为 `origin/<分支>` 时的该分支；配置的主线分支。清单项目身份 MUST 来自外网镜像记录。

#### Scenario: 基于发布分支开发
- **WHEN** `hotfix/x` 创建时选择基准 `release/1.2`
- **THEN** 回传清单中 `refs/heads/hotfix/x` 的基准为 `release/1.2`

#### Scenario: 应用外创建的跟踪分支
- **WHEN** 分支 `feature/xxx` 没有记录的基准，其上游为 `origin/CT_REL`
- **THEN** 回传清单中 `refs/heads/feature/xxx` 的基准为 `CT_REL`

### Requirement: 回传序号
回传序号 SHALL 由外网镜像记录统一分配并在发布成功后加 1，不同工作区导出的回传包不会重号。

#### Scenario: 两个工作区先后导出
- **WHEN** 先从 `feature/a` 导出回传 #4，再从 `feature/b` 导出
- **THEN** 第二个包的序号为 #5

### Requirement: 未提交修改提醒
导出时，若所选分支所在的任一工作区或开发仓库工作树有未提交修改，系统 SHALL 在结果中提醒这些修改没有被导出。该提醒 MUST NOT 阻止导出。

#### Scenario: 工作区有未提交修改
- **WHEN** `feature/a` 所在的工作区有未提交修改
- **THEN** 导出成功，结果中显示“feature/a 所在工作区有未提交修改，未包含在回传包中”
