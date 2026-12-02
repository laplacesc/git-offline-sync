# Spec Delta

## Purpose

外网端基于唯一的开发仓库管理多个并行工作区，每个工作区对应一个开发分支，后端可选 git worktree 或 ovnfs checkout，统一提供创建、查看、刷新基线、收回提交与删除。

## ADDED Requirements

### Requirement: 工作区模型
工作区 SHALL 由名称、后端类型（`worktree` 或 `ovnfs`）、目录、开发分支和基准分支组成；开发仓库自身的主工作树也作为一个工作区显示，不可删除。工作区名称在同一同步项目内 MUST 唯一，只能包含小写字母、数字、`.`、`_`、`-`。

#### Scenario: 名称冲突
- **WHEN** 用户新建工作区时使用已存在的名称
- **THEN** 系统拒绝创建并提示名称已被使用

### Requirement: 后端可用性
系统 SHALL 在外网端检测 ovnfs 是否可用（命令存在、版本满足要求、守护进程可启动）。不可用时，新建工作区只提供 git worktree，并说明原因；git worktree 始终可用。

#### Scenario: 未安装 ovnfs
- **WHEN** 外网机器上找不到 ovnfs
- **THEN** 新建工作区时 ovnfs 选项不可选，提示“未检测到 ovnfs”，git worktree 可正常使用

### Requirement: 新建工作区
新建工作区时，用户 SHALL 选择后端，并选择“新建分支”（输入分支名，基准分支取自镜像中的分支）或“使用已有本地分支”。新建分支 MUST 从 `origin/<基准分支>` 创建并记录其基准。分支已被其他工作区占用时 MUST 拒绝。

#### Scenario: 以 worktree 新建分支
- **WHEN** 用户选择 worktree、新分支 `feature/login`、基准 `main`
- **THEN** 开发仓库中出现分支 `feature/login`，指向 `origin/main`，并在新目录中检出

#### Scenario: 以 ovnfs 新建分支
- **WHEN** 用户选择 ovnfs、新分支 `feature/login`、基准 `main`
- **THEN** 开发仓库中出现分支 `feature/login`，并打开一个检出该分支的 ovnfs checkout；开发仓库的工作树与未提交修改不受影响

#### Scenario: 分支已被占用
- **WHEN** 选择的已有分支正被另一个工作区检出
- **THEN** 系统拒绝创建并指出占用它的工作区

### Requirement: 工作区列表
外网的工作区页 SHALL 列出每个工作区的名称、后端、目录、分支、基准分支、最新提交、是否有未提交修改、相对基准的新提交数，以及 ovnfs 工作区中尚未收回到开发仓库的提交数。目录已丢失的工作区 MUST 显示为“失效”并允许清理记录。

#### Scenario: 查看工作区
- **WHEN** 用户打开工作区页
- **THEN** 每个工作区显示一行状态，ovnfs 工作区额外显示“未收回 N 个提交”

#### Scenario: worktree 目录被手动删除
- **WHEN** 某个 worktree 的目录已不存在
- **THEN** 该工作区显示“失效”，用户可以清理它，分支保留在开发仓库

### Requirement: 刷新基线
开发仓库同步后，用户 SHALL 能刷新工作区的基线，使工作区中的 `origin/*` 与开发仓库一致。刷新 MUST NOT 修改工作区的分支、暂存区和工作树；变基或合并由用户在工作区内自行完成。worktree 工作区与开发仓库共享引用，无需单独刷新。

#### Scenario: 刷新 ovnfs 工作区
- **WHEN** 外网导入新包并同步开发仓库后，用户刷新某个 ovnfs 工作区
- **THEN** 该工作区中的 `origin/main` 指向开发仓库中最新的 `origin/main`，工作区文件不变

### Requirement: 收回提交
对 ovnfs 工作区，系统 SHALL 提供“收回提交”，把工作区分支的提交写回开发仓库同名分支，不改动开发仓库当前检出的文件。开发仓库中的同名分支不是工作区分支的祖先时，MUST 拒绝并说明已分叉。工作区存在未提交修改时 SHALL 提示这些修改不会被收回。

#### Scenario: 收回新提交
- **WHEN** ovnfs 工作区在 `feature/login` 上新增 3 个提交，用户执行收回
- **THEN** 开发仓库的 `feature/login` 前进到工作区的最新提交，开发仓库工作树不变

#### Scenario: 开发仓库分支已分叉
- **WHEN** 开发仓库的 `feature/login` 有工作区中没有的提交
- **THEN** 系统拒绝收回，提示先在工作区中整合

### Requirement: 删除工作区
删除工作区 SHALL 保留开发仓库中的分支。工作区有未提交修改，或 ovnfs 工作区有未收回的提交时，系统 MUST 列出这些内容并要求二次确认；未确认时不删除。

#### Scenario: 删除有未提交修改的工作区
- **WHEN** 用户删除一个有未提交修改的工作区
- **THEN** 系统列出被修改的文件，用户确认后才删除，分支仍保留在开发仓库

#### Scenario: 删除有未收回提交的 ovnfs 工作区
- **WHEN** ovnfs 工作区有 2 个提交尚未收回
- **THEN** 系统提示这些提交会丢失，并提供“先收回再删除”

### Requirement: 打开工作区
用户 SHALL 能在系统文件管理器或终端中打开工作区目录，也能复制工作区路径。

#### Scenario: 在终端中打开
- **WHEN** 用户对某个工作区选择“在终端中打开”
- **THEN** 系统用默认终端打开该工作区目录
