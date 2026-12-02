# Design

## Context

动机见 proposal.md。影响方案的现状与约束：

- v2 的核心正确性大部分值得保留，但散落在 `src-tauri/src/core/sync.rs`（2175 行）与 `review.rs` 中，与 Patch、接续序号、旧格式兼容交织。重写以“领域模块 + 复用已验证的底层原语”为原则：`git.rs` 的进程树取消/超时/脱敏、`storage.rs` 的原子写与进程锁、引用事务（`update-ref --stdin` + CAS）、`FrozenRemote` 推送冻结，都是经过回归测试的原语，按新模块重新组织而不是重新发明。
- 两端都只依赖 Git CLI；内网可能没有 ovnfs。ovnfs v0.12 的 checkout 挂载在全局目录（默认 `~/checkouts/<name>`），名称全局唯一；checkout 中的 Git 引用是打开时的副本，提交留在 checkout 中，直到 `land`、`apply --branch` 或源仓库 fetch。
- 需同时交付 macOS 与 Windows（含 Windows slim 包），`.github/workflows/build.yml` 负责签名与 `latest.json`。

## Goals / Non-Goals

**Goals:**

- Rust 核心按能力拆分，每个模块可在不启动 Tauri 的情况下用真实 Git 仓库做集成测试。
- IPC 契约只有一个来源：Rust 类型生成 TypeScript 绑定，前端不再手写 `api.ts` 类型。
- 外网工作区以统一接口屏蔽 worktree 与 ovnfs 的差异，上层（回传导出、界面）不关心后端。
- 界面先在 Stitch 中完成设计系统和全部页面，再按设计实现；实现以本地组件为准，不在运行时依赖 Stitch。

**Non-Goals:**

- 不做内网端的分支开发、rebase、合并冲突处理；内网只接收、快进、推送。
- 不做 Git LFS、子模块的同步。
- 不提供 v2 数据迁移工具。
- 不自建更新服务器，不更换签名密钥。

## Decisions

### D1 后端模块划分

```
src-tauri/src/
  main.rs / lib.rs        Tauri 构建、插件、命令注册、绑定导出
  commands/               每个能力一个文件，只做参数解析、阻塞线程调度、事件转发
  core/
    git/                  runner(进程/取消/超时/日志/脱敏)、refs(事务/快照)、bundle(create/verify/unbundle/list-heads)
    store.rs              原子写、备份、进程锁、Journal
    package.rs            v3 Manifest、命名、SHA-256、冻结副本、发布、包列表与分类
    intranet/{mirror,export,intake,push}.rs
    extranet/{mirror_import,dev_repo,workspace/{mod,worktree,ovnfs},return_export}.rs
    config.rs             应用配置与校验
  ovnfs.rs                ovnfs CLI 适配（--json 解析）
```

备选：保留 `sync.rs`/`review.rs` 两个大文件做裁剪。放弃原因：Patch 与兼容分支深嵌在共享函数里，按能力拆分后每个模块的前置条件与测试才能一一对应 specs。

### D2 IPC 与类型生成

使用 `tauri-specta`（v2）导出 commands 与 events 的 TypeScript 绑定到 `src/bindings.ts`，`pnpm build` 前由 `cargo test export_bindings` 生成并在 CI 中检查无差异。错误统一为 `AppError { kind, message, detail? }`，`kind` 为有限枚举（`Invalid`、`Conflict`、`Stale`、`Cancelled`、`TimedOut`、`Busy`、`Git`、`Io`），前端按 `kind` 决定展示与是否提示“刷新后重试”。

备选：继续手写类型。放弃原因：v2 中 `api.ts` 与 Rust 结构多次不一致，是界面错误的来源之一。

### D3 v3 包清单

```json
{
  "format": 3,
  "kind": "full | incr | back",
  "project": "proj",
  "repoId": "<主线根提交>",
  "mainline": "main",
  "series": "<uuid，full/incr 必填>",
  "seq": 12,
  "createdAt": 1764660000,
  "tool": "3.0.0",
  "payload": { "file": "proj-incr-0012-1a2b3c4d.bundle", "size": 123, "sha256": "…" },
  "refs": [{ "name": "refs/heads/main", "oid": "…", "base": "main（仅 back）" }]
}
```

- 清单写在载荷旁 `<payload>.manifest.json`；`deny_unknown_fields`，`format != 3` 直接拒绝。
- 包身份 = SHA-256(规范化清单 JSON, 去掉 `createdAt` 与 `payload.file`) + 载荷 SHA-256。
- 去掉 v2 的 `base_branch` 顶层字段语义歧义，改名 `mainline`；仍用于项目身份校验与镜像 HEAD 修复。

### D4 序号与恢复

- 内网记录 `<镜像>/offline-sync/state.v3.json`：`{ repoId, series, seq, refs: BTreeMap, exportedAt }`。记录缺失或为空 → 新 `series` 与 `seq = 1` 全量。不扫描传输目录。v2 的内网镜像（`clone --mirror`）可直接复用，首次导出即为新序号组全量。
- 导出用 Journal（沿用 v2 `publish_export` 思路）：暂存目录 → 写 journal（目标文件名、新记录）→ rename 载荷与清单 → 写记录 → 删 journal。启动导出或导入前先 `recover_export`。
- 外网记录 `<镜像>/offline-sync/state.v3.json`：`{ repoId, series, seq, backSeq, importedAt }`；外网镜像标记改为 `offlineSync.role=ext-mirror-v3`，v2 外网镜像不被识别，必须导入到新目录。导入分类函数 `classify(state, manifest) -> Next | Imported | Gap{missing} | NeedsConfirm{reason: FullJump|FullRollback|NewSeries} | Rejected{reason}` 同时被列表与导入使用，保证界面分类与核心校验一致。
- 确认对象 `ImportConfirmation { manifestDigest, stateSeq, stateSeries, mirrorRefs }`，与 v2 相同的“绑定导入前状态”语义，但用摘要代替整份清单比较。

### D5 外网工作区

统一接口：

```rust
trait WorkspaceBackend {
    fn create(&self, dev: &Path, spec: &CreateSpec) -> Result<Workspace>;
    fn status(&self, ws: &Workspace) -> Result<WorkspaceStatus>;   // dirty、ahead、unharvested
    fn refresh(&self, ws: &Workspace) -> Result<()>;              // 同步 origin/*
    fn harvest(&self, ws: &Workspace) -> Result<HarvestResult>;   // 收回提交
    fn remove(&self, ws: &Workspace, force: bool) -> Result<()>;
}
```

| 操作 | git worktree | ovnfs checkout |
|---|---|---|
| 创建 | 在开发仓库建分支（新分支从 `origin/<base>`）；`git worktree add <工作区根>/<name> <branch>` | 在开发仓库建分支；`ovnfs new <dev> --name <project>-<name> --rev <branch> --json` 取路径 |
| 刷新 | 共享引用，无需操作 | 在 checkout 内 `git fetch <dev> +refs/remotes/origin/*:refs/remotes/origin/* --prune` 与标签 |
| 收回 | 共享引用，无需操作 | 在开发仓库 `git fetch <checkout> <branch>`，校验开发仓库分支是 FETCH 结果祖先后以 CAS `update-ref` 前进；分支被开发仓库主工作树检出时拒绝并提示在主工作树中自行合并 |
| 未收回数 | 0 | `rev-list --count refs/heads/<branch>..<checkout HEAD>` |
| 删除 | `git worktree remove [--force]`，失效目录用 `git worktree prune` | `ovnfs rm <name> [--force]`（`--if-id` 防误删同名新实例） |

- 工作区记录存于开发仓库 `.git/offline-sync/workspaces.json`（名称、后端、路径、分支、基准、ovnfs id），基准同时写入 `branch.<name>.offlineSyncBase`，worktree 与主仓库共享。
- 不使用 `ovnfs land` / `ovnfs apply`（不带 `--branch`）：它们会改动开发仓库检出的文件，违背“不触碰未提交修改”。不用 `ovnfs apply --branch` 的原因：它新建分支名，收回语义需要写回原分支并做祖先校验，直接 `fetch` + CAS 更可控。
- ovnfs 名称全局唯一，加项目名前缀；路径由 ovnfs 决定，因此“工作区根目录”只用于 worktree。
- ovnfs 适配只调用 `--json` 输出；版本检测 `ovnfs version`，最低 0.12。

备选：只支持 worktree。放弃原因：用户确认外网可能装 ovnfs，且 CoW checkout 对大仓库并行开发更省空间。

### D6 内网回传接收

- 工作仓库（非裸，`origin` = GitLab）与镜像分离：镜像只用于导出，工作仓库只用于接收与推送，避免导出快照混入回传分支。
- 接收前若缺依赖提交，先 `git fetch origin` 一次再校验（v2 要求用户手动 fetch）。
- 接收记录存为 `refs/offline-sync/receipts/<key>` 指向 JSON blob；推送状态记录在 `refs/offline-sync/pushed/<key>/<分支>`，清理接收分支不删除记录。
- 接收分支统一 `review/<seq>/<原名>`，取消 v2 的“直接写入同名分支 / -import-N 后缀”三种分支命名，快进成为显式操作。

### D7 推送

沿用 v2 `prepare_push` / `execute_push` 语义与 `FrozenRemote`（一次性别名绕过 insteadOf，URL 不写入仓库配置），计划存内存、一次有效；执行后用独立 30 秒超时的 `ls-remote` 核实。

### D8 前端架构

- 目录：`src/app`（路由外壳、导航、主题）、`src/features/{intranet,extranet,workspaces,returns,settings,update,log}`、`src/ui`（基于 Radix 的本地基础组件）、`src/bindings.ts`（生成）。
- 状态：`@tanstack/react-query` 管理查询缓存与失效；修改操作统一走 `useOperation`（单飞、取消、日志关联、完成后失效相关查询）。不引入路由库，页面切换用内部状态。
- 样式：Tailwind v4 + CSS 变量 token，token 取自 Stitch 设计系统导出；字体用 `@fontsource` 本地打包（正文 Inter/思源黑体系统回退，等宽 JetBrains Mono）；图标 `lucide-react`。
- 原生标题栏：macOS `titleBarStyle: Overlay` + 拖拽区；Windows 使用系统标题栏（去掉自绘窗口按钮与 `desktop-caption` 权限）。

备选：保留 shadcn/ui 约定。放弃原因：用户确认不受现有约定限制，Stitch 产出的设计 token 与组件形态直接落到本地组件更简单；Radix 继续保证无障碍。

### D9 Stitch 设计流程

1. 建 Stitch 项目“Git 离线同步 v3”，创建设计系统（桌面工具、信息密度中高、中性色 + 单一强调色、状态色区分成功/警告/错误、浅色与深色）。
2. 生成页面（桌面 1200×760）：内网概览、内网回传、外网概览（含导入队列）、外网工作区、外网回传导出、设置（项目编辑 + 更新 + Git/ovnfs 检测）、导入确认对话框（引用变化 diff）、推送确认对话框、空状态/首次引导。
3. 下载每屏 HTML 与截图存入 `design/stitch/`，作为实现与评审基准；实现时把 token 写入 `src/styles/theme.css`，不直接复制 Stitch HTML。

### D10 测试策略

- Rust：`src-tauri/tests/` 按能力分文件（`package.rs`、`intranet_export.rs`、`extranet_import.rs`、`workspace.rs`、`return_flow.rs`、`push.rs`、`safety.rs`），用临时目录中的真实 Git 仓库与本地 bare 远端；ovnfs 测试在检测不到 ovnfs 时跳过并打印原因。保留 `git.rs` 的进程树超时测试。
- 端到端：一个 `e2e.rs` 走完整循环：内网建镜像 → 全量导出 → 外网导入 → 建工作区提交 → 回传 → 内网接收 → 推送到本地 bare 远端 → 增量导出 → 外网导入。
- 前端：vitest + Testing Library，mock 生成的 bindings，覆盖导入分类展示、确认对话框门控、操作单飞与取消。

## Risks / Trade-offs

- [一次性不兼容，两端必须同时升级] → v3 首次启动显示升级说明；README 写明升级步骤（两端升级 → 内网强制全量 → 外网新目录导入）；外网读取到 format 1 清单时给出明确提示。
- [ovnfs 守护进程或挂载不可用导致工作区失效] → 状态检测把 ovnfs 工作区标为“不可用”而非删除记录；分支始终在开发仓库中，收回前的提交只在 checkout 中，删除前强制提示。
- [ovnfs CLI 输出格式变化] → 只依赖 `--json` 字段 `name/id/path/source/dirty`，适配层集中在 `ovnfs.rs` 并有解析测试；最低版本检测。
- [原地重写期间主分支长期不可用] → 在 `v3` 分支上开发，完成端到端测试与双平台验收后合入并发布 3.0.0；v2 维护从 `v2.1.21` 标签拉分支。
- [`tauri-specta` 版本与 Tauri v2 插件兼容性] → 先做脚手架验证（任务 1.x），不兼容时退回 `ts-rs` 生成类型 + 手写薄 invoke 层。
- [推送结果未知时用户重复推送] → 结果未知不自动重试；再次准备推送会读取远程最新状态，lease 防止覆盖。

## Migration Plan

1. 在 `v3` 分支原地重写；删除 v2 的 Patch、内网分支管理相关代码与测试，不保留兼容层。
2. 版本号 `3.0.0`；应用配置文件改名 `config.v3.json`，检测到旧 `config.json` 时只提示不读取。
3. 发布说明 `docs/releases/v3.0.0.md` 写明不兼容与升级步骤；沿用现有 updater 公钥与 `latest.json` 渠道，v2 可应用内升级。
4. 回滚：用户可从 Releases 安装 v2.1.21；v3 不修改 v2 的镜像状态文件名以外的数据——v3 状态文件名改为 `offline-sync/state.v3.json`，v2 文件原样保留，回退后 v2 仍能继续使用原镜像。
