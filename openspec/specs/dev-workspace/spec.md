# dev-workspace Specification

## Purpose
外网端基于唯一的开发仓库管理多个并行工作区，每个工作区对应一个开发分支，后端可选 git worktree 或 ovnfs checkout，统一提供创建、查看、刷新基线、收回提交与删除。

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
