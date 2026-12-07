# Design

## Context

动机见 proposal.md - Why。和方案相关的现状：

- `workspace/ovnfs.rs` 的 `Target::recorded` 用 `Record.branch` 作为收回分支，`Target::external` 用 `repo::current_branch`。列表、回传导出（`ovnfs_targets`）、收回、删除前的“未收回”统计都经过 `Target`，所以只改这一处就能让它们都跟随当前分支。
- `ovnfs::harvest` 先把 checkout 的分支 fetch 到私有引用 `refs/offline-sync/harvest/<id>`，核对后在 `refs::with_locked_heads` 里用 `refs::apply` 做 CAS 更新。`refs::apply` 把多条 `RefUpdate` 交给一次 `git update-ref --stdin` 事务，要么全部成功，要么全部不变。
- `workspace::harvest` 持有 `OperationLock`，记录文件的读写（`load`/`save`）也在这把锁下进行。
- 终端启动在 `core/terminal.rs`：`preset_launch` 生成一个 `Launch`，`open` 按 `wait` 决定等待退出还是后台运行。Tern 现在用 `tern DIR`，WezTerm 用 `wezterm start --cwd DIR`，两者都会新开窗口。

## Goals / Non-Goals

**Goals:**
- 收回、未收回统计、回传标记都以 checkout 当前分支为准。
- 改名收回后，开发仓库和工作区记录与 checkout 一致，不留下过期分支。
- Tern、WezTerm 优先在已打开的窗口中开标签页。

**Non-Goals:**
- 不在应用内提供“重命名分支”操作。
- 不处理 worktree 后端（它和开发仓库共享引用，改名已经同步）。
- iTerm2、Terminal、Warp、Ghostty 的标签页打开方式本次不做。

## Decisions

### 1. `Target::recorded` 改为读取当前分支

`Target::recorded(g, r)` 的 `branch` 改为 `repo::current_branch(g, dir)`，并新增字段 `recorded_branch: Option<String>`（外部 checkout 为 `None`），供收回后判断是否改名。三个调用方（`list`、`ovnfs_targets`、`ovnfs_target`）一起改成传入 `g`。

备选：只在 `harvest` 里读当前分支。不采用，因为列表和回传导出的“未收回”统计会继续按旧分支计算，显示为 0。

### 2. 旧分支删除与新分支更新放在同一事务

`ovnfs::harvest` 增加参数 `retire: Option<Retire>`，其中 `Retire { branch, oid }` 是调用方认为可以删除的旧分支和它当时的提交。`ovnfs::harvest` 在已有的核对之后，再检查：
- `oid` 是新提交的祖先（`repo::is_ancestor(dev, oid, new)`）；
- `refs::branch_heads(dev, old).1` 为空，即没有被任何工作树检出、bisect 或 rebase。

两项都满足时，`update` 数组里追加 `RefUpdate { name: refs/heads/<old>, old: Some(oid), new: None }`，和新分支更新一起提交。CAS 保证收回期间旧分支被改动时整个事务失败，不会出现新分支已更新、旧分支却被误删的情况。

不满足时只更新新分支，`HarvestOutcome` 中新增 `retired: Option<String>` 和 `kept_reason: Option<String>`，用于写日志。

调用方 `workspace::harvest` 负责判断“其他工作区或外部 checkout 是否在用旧分支”（复用 `occupant` 的逻辑，排除当前工作区），通过后才传入 `retire`。原因是这部分需要读取记录和 ovnfs 列表，属于 `workspace` 模块。

备选：先更新新分支，再单独删除旧分支。不采用，两步之间失败会留下不一致状态。

### 3. 记录更新在收回成功后进行，且在提交数为 0 时也执行

`workspace::harvest` 在 `ovnfs::harvest` 返回后，如果 `recorded_branch != branch`：
- 把 `Record.branch` 设为新分支并 `save`；
- 如果 `branch.<新>.offlineSyncBase`（`BASE_KEY`）不存在，从 `Record.base` 或旧分支的配置写入；旧分支已删除时 unset 它的 `BASE_KEY`。

`ovnfs::harvest` 在“开发仓库分支已与 checkout 相同”时提前返回，提交数为 0。这条路径也要执行记录更新和旧分支清理，这样上一次收回后保存记录失败的情况下，再收回一次就能补上。

### 4. 分支占用同时看记录分支和当前分支

`occupant` 中对 ovnfs 记录的判断改为：`r.branch == branch` 或其 checkout 当前分支 `== branch`。只看其中一个都会漏判：收回前记录还是旧名，收回后 checkout 可能又切走了。

### 5. 前端只改提示和 `expected_branch`

`Workspaces.tsx` 中 `switched` 的黄字改为“将收回到 {currentBranch}（记录的分支：{branch}）”。收回调用传 `currentBranch` 作为 `expected_branch`，后端已有的 `stale` 校验负责拦住确认后又切换分支的情况。IPC 签名不变。

### 6. 终端：先尝试开标签页，失败时退回

`Launch` 增加 `tab: Option<(PathBuf, Vec<OsString>)>`，即先尝试的程序和参数：
- Tern：`<Tern.app>/Contents/MacOS/tern new tab --cwd DIR`
- WezTerm：`<WezTerm.app>/Contents/MacOS/wezterm cli spawn --cwd DIR`

`open` 先运行 `tab` 并等待退出，最多 5 秒（轮询 `try_wait`，超时就 kill，按失败处理）。退出码为 0 即完成，否则执行原来的 `program`/`args`。只有退回后的启动也失败时，才按现有格式报错，错误中附带标签页尝试的 stderr。

备选：先检测终端是否在运行（`pgrep` 或 `tern ls`）。不采用，因为多一次调用而且有竞态；直接尝试再退回更简单。

## Risks / Trade-offs

- [用户把 checkout 切到 `main` 后收回，目标就变成开发仓库的 `main`] → 只允许快进的保护仍然有效；界面显示“将收回到 main”，并通过 `expected_branch` 绑定用户看到的分支。
- [自动删除用户以“使用已有分支”建工作区时选的分支] → 只在旧分支已包含在新分支中、且无人使用时删除，不会丢提交；日志会写明删除了哪个分支以及它的提交。
- [`tern new tab` / `wezterm cli spawn` 新开的标签页可能不会把窗口带到前台] → 实现时在本机验证；如果不会，标签页创建成功后补一次激活应用（`open -b <bundle id>`，不带路径参数），并确认这样不会另开窗口。
- [Tern 未运行时 `tern new tab` 的行为未验证：可能报错，也可能启动 Tern] → 两种情况都可以接受：报错就退回 `tern DIR`；启动了就已经完成。实现时确认。
- [标签页尝试最长阻塞 5 秒] → 只在终端异常时才会出现；`open_terminal` command 本身是异步的，不会卡住界面。

## Migration Plan

不需要数据迁移。旧记录在下一次改名收回时自动更新。回滚时还原代码即可：已更新的记录用的是新分支名，与 checkout 一致，旧版本也能直接使用。
