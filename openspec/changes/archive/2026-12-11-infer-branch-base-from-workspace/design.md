# Design

## Context

- `workspace::base_of(g, dev, branch) -> Option<String>`（`src-tauri/src/core/extranet/workspace/mod.rs:93`）只看 `branch.<b>.offlineSyncBase` 和 `branch.<b>.remote/merge`。`None` 时，调用方各自 `unwrap_or(mainline)`：`return_export.rs:131`、`:195`、`workspace/mod.rs:290`。`mod.rs:249`（主工作树）与 `:407`（使用已有分支新建工作区）保留 `None`。
- 工作区记录（`offline-sync/workspaces.json`）中的 `Record.base` 是工作区创建时的基准，跟工作区绑定，不跟分支绑定。工作区页显示的 `CT_REL` 就来自这里（`mod.rs:263`）。
- 工作区目录当前检出的分支可以用 `repo::current_branch(g, Path::new(&r.path))` 读到；`occupant` 已经用这种方式判断 ovnfs 占用。worktree 后端的检出关系也可以从 `refs::branch_heads` 或 `git worktree list` 得到。
- 回传包的 `RefEntry.base` 只是字符串，格式不需要变。

## Goals / Non-Goals

**Goals:**
- 所有读取分支基准的地方共用一个解析函数，这个函数返回基准和来源。
- 在工作区里另建的分支，基准取自工作区，并在导出后固化到分支上。

**Non-Goals:**
- 不改 git hook，也不监听工作区内的 `checkout -b`，不在分支创建时立即写入基准。
- 不从提交图推断基准（例如找 merge-base 最近的 `origin/*`）。
- 不修改内网接收逻辑和包格式。
- 不自动修正已导出包的基准。

## Decisions

1. **解析结果带来源。** 新增 `BaseSource { Recorded, Upstream, Workspace, Mainline }`。把 `base_of` 改成 `resolve_base(g, ctx_like, branch) -> (String, BaseSource)`，由它统一处理主线回退，调用方不再各自 `unwrap_or`。需要 `Option` 语义的调用方（主工作树、使用已有分支新建）在 `Mainline` 时按原样当作“无记录基准”处理。
   - 备选：保留 `Option`，另加一个工作区查找函数。这样调用方会继续各自拼规则，规范要求的“同一规则”又会分叉，所以不采用。
2. **工作区匹配：只看应用记录的工作区，且记录里必须有 `base`。** 遍历 `records`，找 `current_branch(r.path) == branch` 的那一个。外部 worktree 和外部 ovnfs checkout 没有记录的基准，不参与匹配。如果同一分支在多个记录工作区中都被检出（git worktree 不允许，ovnfs 可能出现），只有它们的基准都相同时才采用，否则回退到主线并给出警告。
3. **优先级排在上游之后。** 显式上游比“碰巧检出在哪个目录”更能说明用户的意图，所以顺序是：记录的基准 → 上游 → 所在工作区 → 主线。
4. **导出成功后再固化。** 在 `export` 发布成功后，对 `BaseSource::Workspace` 的分支执行 `git config branch.<b>.offlineSyncBase <base>`。只在发布成功后写，取消或失败的导出不留副作用。列表查询不写配置，保持只读。
   - 备选：在列表时就写入。这样一次只读查询就会改动用户仓库，所以不采用。
5. **把来源暴露给界面。** `ReturnBranch` 增加 `base_source: BaseSource`（specta 导出）。`Mainline` 时基准列用 warning 色，并加 tooltip“未找到记录的基准、上游或所在工作区，按主线推断”。导出遇到 `Mainline` 时往 `warnings` 追加一条提醒，不阻止导出。
6. **所属工作区。** `branches()` 计算 `workspace` 时，在按 `r.branch == branch` 匹配之后，再按记录工作区的当前检出分支匹配；这一步复用 Decision 2 的查找结果。

## Risks / Trade-offs

- [遍历记录工作区，对每个工作区读一次 `current_branch`，会多出 N 次 git 调用] → 每次列表或导出只查一次，结果按分支缓存在一个 map 里；工作区数量很少。
- [ovnfs checkout 已失效或目录不可读] → `current_branch` 返回 `None`，视为不匹配，最终回退到主线并提示，不报错。
- [用户本来就想基于主线，却恰好在 `CT_REL` 工作区里建了分支] → 基准会是 `CT_REL`。用户可以手动设置 `branch.<b>.offlineSyncBase` 覆盖，因为它优先级最高。这个情况写进 tooltip 说明。

## Migration Plan

不需要迁移。已有的错误分支（如 `hotfix/648383`），只要仍检出在工作区中，下次列表就会显示正确的基准，重新导出时会固化。已经导出的 `cloudtip-back-0006.bundle` 不受影响，需要人工确认内网接收时用的基准。
