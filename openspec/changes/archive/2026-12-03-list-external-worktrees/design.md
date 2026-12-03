# Design

## Context

动机参见 proposal.md。现状：

- `workspace::list` 依次输出主工作树、`workspaces.json` 中的记录、外部 ovnfs checkout，不读取 `git worktree list`。
- `workspace::dirs` 为打开目录和终端提供路径白名单，只包含记录和外部 ovnfs checkout。外部 worktree 即使列出来，打开也会被 `paths::check` 拒绝。
- 分支占用检查（`refs::branch_heads`）已经扫描全部 worktree，不需要修改。
- worktree 与开发仓库共享引用，提交直接落在开发仓库的分支上，因此没有“收回”和“刷新基线”的需要。
- `base_of` 只读取 `branch.<b>.offlineSyncBase`，调用方各自回退到主线或 `None`。
- `WorkspaceKind` 目前为 `Main | Recorded | External`，其中 `External` 专指 ovnfs checkout；`WorkspaceRef::External` 用 `checkoutId` 定位。

## Goals / Non-Goals

**Goals:**

- 列出外部 worktree，并在打开路径时放行。
- 在一处统一分支基准规则，列表、新建和回传都调用它。

**Non-Goals:**

- 删除外部 worktree，或把它“纳入管理”。
- 自动 `git worktree prune`。
- 识别源目录不是开发仓库、但共享同一对象库的其他克隆。

## Decisions

### 1. 外部 worktree 的识别

在 `list()` 中调用 `repo::list_worktrees(g, dev)` 获取 worktree，跳过以下几类：`main`（主工作树）、`bare`、`prunable`，以及路径与某条 worktree 记录相同（`repo::same_dir`）的项。剩下的就是外部 worktree。名称取目录名；目录名与记录名重名时不做处理，因为它们是不同的行，React 的 key 用路径区分。

备选：按分支匹配记录。不采用，因为用户可能在应用创建的 worktree 里切换了分支，按分支匹配会把同一个目录显示两次。

### 2. 类型建模

`WorkspaceKind` 保持 `External`，用 `backend` 区分 `worktree` 和 `ovnfs`。前端已经按 `backend` 显示徽标，`external` 也已用于隐藏删除。外部 worktree 的 `checkoutId` 为 `None`。

前端判断无需新增分支：`harvestable`（`backend === "ovnfs" && !main`）和“更新 origin/* 引用”菜单都只针对 ovnfs，外部 worktree 是 `worktree` 后端，自然不会显示这两项；删除入口已按 `kind === "recorded"` 限定。列表 key 目前是 `` `${kind}:${checkoutId ?? name}` ``，外部 worktree 没有 `checkoutId`，可能与同名记录冲突，改为使用路径。

外部徽标的提示文字按后端区分：ovnfs 显示“删除请使用 ovnfs”，worktree 显示“删除请使用 git worktree remove”。`WorkspaceRef` 不新增变体，因为外部 worktree 不接收任何写操作命令。

备选：新增 `ExternalWorktree` 类型。不采用，因为它会让前端多一套判断分支，而行为上只是 `External` 与 `worktree` 后端的组合。

### 3. 路径白名单

`dirs()` 追加外部 worktree 的路径，过滤规则与第 1 条共用一个函数 `external_worktrees(g, dev, records)`。函数在开发仓库不可用时返回空。

### 4. 统一基准规则

`base_of(g, dev, branch)` 依次检查：

1. `offlineSyncBase`
2. `branch.<b>.remote == "origin"`，且 `branch.<b>.merge` 以 `refs/heads/` 开头时，取其后缀
3. `None`

各调用方保持“`None` → 主线”的回退。新建工作区选择“使用已有分支”时，`create` 会把 `base_of` 的结果写入 `offlineSyncBase`，于是基准在创建时就固定下来，之后上游变化也不会影响。这与“新建分支”的行为一致。

开发仓库的 `origin` 就是外网镜像，`origin/<x>` 与内网 `refs/heads/<x>` 一一对应，因此上游可以直接作为基准。如果上游是其他 remote，或是本地分支（`remote = .`），则跳过这一步，回退到主线。

### 5. 回传导出的所属工作区

`return_export::branches` 的标签优先级改为：

ovnfs target > 记录 > 外部 worktree（目录名，按分支匹配其检出分支）> 主工作树（“开发仓库”）

外部 worktree 只用于显示标签，不提供 `harvest_target`。

### 6. rebuild-v3 的 return-export 规范

`rebuild-v3` 尚未归档，它的 `return-export` 规范中“记录分支基准”写着“未记录时为配置的主线分支”。本变更的 `dev-workspace` 新增“分支基准”需求，归档后两份主规范会同时存在且互相矛盾。

处理方式：本变更归档前，先归档 `rebuild-v3`（把 `return-export` 同步到主规范），再对 `return-export` 补一个 MODIFIED delta，或者在归档时直接让该需求引用 `dev-workspace` 的“分支基准”。这一步记在 tasks 的 Workflow follow-up 中。

## Risks / Trade-offs

- [回传清单的 `base` 与旧版本不同]：内网接收只用 `base` 做显示和公共历史校验，换成上游分支后校验仍成立。发布说明需注明这一变化。
- [上游指向一个已在镜像中删除的分支] → `origin/<x>` 不存在时，列表中的新提交数显示为空（沿用现有 `rev_exists` 判断），回传包的 `base` 仍写该分支名。内网侧不受影响。
- [同一分支同时被外部 worktree 和主工作树占用]：git 不允许这种情况，无需处理。
- [`git worktree list` 列出已移动但未修复的 worktree]：只要 git 没有标记为 prunable，就按原路径显示；目录不存在时 `fill_dir_status` 会读取失败，各字段为空。可接受，不另设“失效”状态，因为外部项不提供清理。

## Migration Plan

无数据迁移。回滚到 v3.1.0 后，外部 worktree 不再显示，基准恢复为主线，不影响任何已有记录。
