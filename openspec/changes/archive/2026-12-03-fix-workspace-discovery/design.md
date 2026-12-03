# Design

## Context

问题见 proposal.md - Why。相关现状：

- `src/features/shared.tsx` 的 `revealPath` 对目录调用 `@tauri-apps/plugin-opener` 的 `openPath`，对文件调用 `revealItemInDir`。`src-tauri/capabilities/default.json` 只有 `opener:default`，不含 `opener:allow-open-path`，所以打开目录被拒绝。`open_terminal(path)` 只检查目录是否存在，不限制范围。
- 工作区数据来自开发仓库 `.git/offline-sync/workspaces.json` 中的记录（`Record`，含 ovnfs 的 `checkout` 名称与 `checkout_id`）。`ovnfs ls --json` 返回 `{name, id, path, source, base, git, dirty, created, touched}`，当前只用于判断已记录 checkout 是否存活。
- 工作区命令（刷新、收回、删除）用工作区名称在记录中查找。外部 checkout 没有记录。
- `src/styles/theme.css` 中 `--log-bg` / `--log-fg` 在浅色主题下也是深色值（`#18181b` / `#e4e4e7`），来源于 Stitch token 表，所以浅色主题下日志区仍是深色。
- `open_terminal` 按平台写死终端：macOS `open -a Terminal`，Windows 先 `wt -d`，失败回退 `cmd`。`AppConfig`（`src-tauri/src/core/config.rs`）为 `deny_unknown_fields`，当前没有终端设置。

## Goals / Non-Goals

**Goals:**

- 打开目录、定位文件、打开终端都由核心层按当前项目校验路径后执行。
- 外部 checkout 复用 ovnfs 工作区的状态计算、刷新和收回逻辑，不复制一套实现。
- 日志面板只通过语义 token 适配主题，不在组件里判断主题。
- 终端的检测与启动参数都在核心层，界面只展示选项。

**Non-Goals:**

- 不把外部 checkout 写入工作区记录，也不提供“收编为工作区”。
- 不删除外部 checkout，不调用 `ovnfs rm`、`land`、`apply`。
- 不发现应用外创建的 git worktree（`git worktree list` 中非记录的条目）；本次只处理 ovnfs。
- 不支持为不同项目设置不同终端；终端是全局设置。
- 不支持 Linux 终端预设（应用只发布 Windows 与 macOS）。

## Decisions

### 1. 打开路径改为 Rust 命令

新增命令 `open_path(projectId, path, reveal)`：核心层计算允许的根目录集合（项目的传输目录、镜像目录；内网的工作仓库；外网的开发仓库、工作区根目录，以及当前工作区列表中的全部目录，包括外部 checkout），对请求路径做 `canonicalize` 后判断是否等于某个根或位于其下，再通过 `tauri_plugin_opener::OpenerExt` 的 `open_path` / `reveal_item_in_dir` 执行。`open_terminal` 增加同样的 `projectId` 参数和校验。

备选：在 capability 中授予 `opener:allow-open-path` 并配置 `$HOME/**` 范围。拒绝原因：项目目录可以在任意盘符、任意位置，静态 scope 要么过宽要么不够；而核心层已经知道项目配置，校验放在 Rust 侧符合“业务校验留在核心层”的约定。前端移除 `@tauri-apps/plugin-opener` 的 `openPath` / `revealItemInDir` 调用；`openUrl`（发布页）保留。

路径比较规范化：两边都 `canonicalize`（解析符号链接，macOS 上 `/var` → `/private/var`），失败（不存在）直接报“目录不存在”。

### 2. 工作区引用改为带种类的标识

`WorkspaceStatus` 增加 `kind: "main" | "recorded" | "external"`（替代现有 `main: bool`）和 `checkoutId`。工作区命令参数从 `name` 改为 `WorkspaceRef`：

- `{ kind: "recorded", name }`：按现有记录查找。
- `{ kind: "external", checkoutId }`：每次重新执行 `ovnfs ls`，按 ID 找到 checkout，并确认其 `source` 仍解析到本项目开发仓库。

用 ID 而非名称，因为 ovnfs 名称可以被删除后复用；ID 能保证操作的就是列表中看到的那个实例。

### 3. 外部 checkout 的判定

外部 checkout = `ovnfs ls` 中 `git == true`、`source` canonicalize 后等于开发仓库 canonicalize、且 ID 不等于任何记录的 `checkout_id`。`Checkout` 解析增加 `git` 字段（默认 false）。

### 4. 复用 ovnfs 后端逻辑

把 `workspace/ovnfs.rs` 中 `refresh` / `unharvested` / `harvest` 的输入从 `&Record` 改为一个轻量视图 `Target { label, dir, branch }`。记录工作区传记录的分支；外部 checkout 传 `repo::current_branch(dir)`，为 `None`（分离 HEAD）时收回报 Conflict“checkout 未检出分支，请先切换到分支再收回”，列表中未收回数显示为空。收回用的临时引用名改为基于 checkout ID，避免与记录工作区名称冲突。

### 5. 占用检查与回传标记

`occupant()` 增加外部 checkout 的当前分支，提示“分支 X 正被外部 ovnfs checkout <name>（<path>）检出”。`return_export.rs` 现在通过 `workspace::records` 标记未收回；改为调用一个 `workspace::ovnfs_targets(g, ctx)`，返回记录的 ovnfs 工作区与外部 checkout 的 `Target` 列表。ovnfs 不可用时外部列表为空。

### 6. 界面

工作区页对外部 checkout 显示“外部”徽标，名称显示 ovnfs 名称，基准显示主线；操作菜单只有收回提交、刷新基线、在文件管理器中打开、在终端中打开、复制路径。

### 7. 日志面板配色

日志面板继续使用 `log-bg` / `log-fg` 语义 token，但浅色主题下改为浅色值：`--log-bg: #f4f4f5`、`--log-fg: #27272a`；深色主题保持 `#09090b` / `#d4d4d8`。行配色：命令 accent、stdout `log-fg`；stderr、error、info 与时间戳改用日志专用 token `log-warning` / `log-error` / `log-muted`（浅色 `#b45309` / `#b91c1c` / `#52525b`，深色 `#f59e0b` / `#ef4444` / `#a1a1aa`）。实测浅色背景 `#f4f4f5` 上通用的 warning（2.9:1）与 fg-muted（2.33:1）对比度不足，专用 token 使每类行在两种主题下都不低于 4.5:1。`src/app/LogPanel.tsx` 中写死的悬停色、边框改为语义 token。`design/stitch/README.md` 的 token 表同步改为浅色日志值，并注明与 Stitch 原稿的差异。

备选：保持日志区恒为深色（Stitch 原稿做法）。不采用，因为用户明确要求日志跟随主题。

### 8. 终端选择

`AppConfig` 增加 `terminal`：`{ kind: "system" } | { kind: "preset", id } | { kind: "custom", path, args }`；`args` 为参数数组，用 `{dir}` 占位目标目录，未出现 `{dir}` 时以目标目录作为工作目录启动。字段缺省即 system，并且 system 时不序列化（见 Migration Plan）。

新增命令 `terminal_options()`，返回当前平台的预设及是否检测到。预设表在核心层维护，每项有 id、显示名、检测方式和启动参数：

| 平台 | 预设 | 检测 | 启动 |
|---|---|---|---|
| macOS | Terminal（system 默认） | 系统自带 | `open -a Terminal <dir>` |
| macOS | iTerm2、Ghostty、Warp、WezTerm | `/Applications` 或 `~/Applications` 下存在对应 `.app` | `open -a <App> <dir>` |
| macOS | Otty | 存在 `Otty.app` | `open -a Otty <dir>` |
| macOS | Tern | 存在 `Tern.app` | 执行包内 `Contents/MacOS/tern <dir>`（Tern CLI 的“在 DIR 打开标签页”语义） |
| Windows | Windows Terminal（system 默认，若可用） | PATH 中有 `wt.exe` | `wt -d <dir>` |
| Windows | PowerShell | 优先 `pwsh.exe`，否则 `powershell.exe` | 以 `<dir>` 为工作目录、新控制台启动 `-NoExit` |
| Windows | 命令提示符 | `cmd.exe` | 以 `<dir>` 为工作目录 `cmd /c start cmd /k` |

Windows 的 system 默认：检测到 Windows Terminal 用它，否则用命令提示符；这是“系统默认”的定义，不是启动失败后的回退。用户显式选择的预设或自定义程序启动失败时直接报错，错误包含终端显示名与系统错误，不尝试其他终端。所有启动都用参数数组，不经过 shell 拼接。

备选：只提供自定义命令行字符串。不采用，因为命令行字符串需要 shell 解析，与“参数数组调用外部程序”的约定冲突，也难以检测是否已安装。

界面：设置页“环境”卡片增加“终端”选择器（系统默认、检测到的预设、自定义…），未检测到的预设显示但禁用并标注“未安装”；自定义时填写程序路径与参数。保存经核心层校验：preset id 必须属于当前平台，custom 路径必须是存在的绝对路径。

## Risks / Trade-offs

- [`ovnfs ls` 在列表、操作和回传页都会调用，增加延迟] → 一次请求只调用一次并在函数间传递；ovnfs 本身是本地守护进程，耗时为毫秒级。
- [外部 checkout 正被其他程序修改，状态瞬间过期] → 收回沿用 CAS 引用更新和“临时引用 == 读取时的 HEAD”检查，变化时拒绝并提示重试。
- [`canonicalize` 在 Windows 返回 `\\?\` 前缀路径] → 两边都 canonicalize 后比较，不与用户输入的原始字符串比较；传给 opener 的仍是原始路径。
- [命令参数变化导致前端与绑定不一致] → 重新生成 `src/bindings.ts`，CI 已校验生成结果。
- [`AppConfig` 使用 `deny_unknown_fields`，回滚到 v3.0.0 时带 `terminal` 字段的配置会读取失败] → 选择系统默认时不写入该字段；选择其他终端后回滚需要先在新版本中改回系统默认，发布说明写明。
- [macOS 用户把终端装在非标准位置，预设检测不到] → 提供自定义程序路径作为兜底选择。
- [Tern 的包内可执行文件路径或 CLI 语义随版本变化] → 启动失败时按决策 8 直接报错，用户可改用自定义；原生验收覆盖 Tern。
- [浅色日志区与内容区对比较弱] → 使用 `muted` 同值背景并保留顶部边框，原生验收时检查两种主题的可读性。

## Migration Plan

无数据迁移：工作区记录格式不变，外部 checkout 不写入记录。v3.0.0 的配置没有 `terminal` 字段，读取时视为系统默认。只要终端保持系统默认，配置就不会写入新字段，回滚到 v3.0.0 不受影响；选择其他终端后回滚的处理见 Risks。
