# Design

## Context

动机见 proposal.md。与实现相关的现状：

- 所有修改操作经 `commands::mutate(app, label, f)`（`src-tauri/src/commands/mod.rs`）进入单一操作槽，已有操作 id 与 `operationChanged` 事件；只读查询走 `query()`，不经过 `mutate`。`commands/workspace.rs::run` 按 `label` 是否存在在两者间分派。
- `execute()` 为每次调用构造 `Git::new(bin, logger)`，logger 把 `LogEvent { kind, text, ts }` 作为 `git-log` 事件发出；命令行在 `Git::emit` 中经 `redact` 脱敏。命令结束（退出码、耗时）目前不发事件。
- 前端 `src/app/runtime.ts` 把事件追加到内存数组（上限 2000 行），`src/app/LogPanel.tsx` 平铺渲染。
- 六类业务结果大多已在返回值中：`ExportOutcome`、`ImportResult`（含 `ImportOutcome` 与 `devSyncError`）、`IntakeOutcome`、`ReturnExport`、`HarvestOutcome`。`PushOutcome::Pushed` 只有 `target`；推送计划在 `push::execute` 开头即从内存表移除，执行后取不到。
- `core::store::write_json` 提供同目录临时文件 + 重命名 + 备份；配置目录为 `AppState.config_dir`。

## Goals / Non-Goals

**Goals:**
- 实时事件与持久化摘要共用同一套“操作 → 命令 → 输出”结构，前端只有一种渲染模型。
- 摘要的写入集中在 `mutate` 一处，新增修改操作自动被记录。
- 活动页的视觉由 Stitch 先行设计，前端按设计稿实现。

**Non-Goals:**
- 不持久化原始 stdout/stderr。
- 不提供导出（CSV 等）、跨项目汇总视图或按条件搜索历史；列表只支持“全部 / 失败”切换。
- 不记录只读查询（`query()`）。“检查推送”经 `mutate`，照常记录。

## Decisions

### D1. 事件模型：给 `LogEvent` 加 `op`，新增命令结束事件

`LogEvent` 增加 `op: Option<u32>`（修改操作为操作 id，查询为 `None`）与 `cmd: Option<u32>`（操作内命令序号）。`LogKind` 增加 `Exit`，`text` 为空，另带 `code: Option<i32>`、`durationMs`；由 `Git` 在每条命令结束（含超时、取消）时发出。`operationChanged` 在结束时补充 `outcome`。

- 备选：前端按 `operationChanged` 的时间窗切分。否决：查询命令也通过同一 logger 发事件，会被混入；且得不到退出码。
- 备选：logger 改为结构化 span（开始 / 结束回调）。否决：对 `Git` 的改动更大，收益相同。
- 查询的事件（`op = None`）前端直接丢弃，不再显示。

### D2. 摘要在 `mutate` 内组装与写入

`mutate` 增加 `project_id` 参数，并要求返回类型实现新 trait `Summarize`（`fn detail(&self) -> Option<ActivityDetail>`）：六类结果类型给出业务摘要，其余类型（`()`、`String`、`Vec<String>`、`MirrorStatus` 等）用默认空实现。`mutate` 用一个记录器包裹 logger，收集本操作的命令行、退出码、耗时；结束后与结果、`detail()`、错误（已脱敏的 `SyncError` 文本）合成 `ActivityRecord` 写盘，再发 `operationChanged`（带 outcome 与记录 id）。

- 备选：每个命令处理函数自己写记录。否决：12 个调用点重复，且容易漏。
- 写盘失败只发一个 `Error` 日志与前端提示，不改变操作返回值（spec：写摘要失败不影响操作结果）。

### D3. 推送结果自带计划信息

`PushOutcome::Pushed` 增加 `branch`、`from: Option<String>`（推送前远程值）、`to`、`commits`；`Unknown` 增加 `branch`。数据来自 `push::execute` 内已取出的 `stored.plan`。“推送未确认”由 `Unknown` 映射为独立 outcome。

- 备选：`mutate` 前先复制一份计划。否决：命令层需要了解计划内部结构，且计划可能在执行时才被判定过期。

### D4. 存储：每项目一个 JSON 文件，整体原子重写

路径 `<config_dir>/activity/<project_id>.json`，内容 `{ version: 1, records: [...] }`，新的在前，最多 500 条。每次追加读取 → 截断 → `store::write_json`。500 条摘要约数百 KB，重写成本可忽略；与现有状态文件同一套原子写与备份规则。

- 备选：JSONL 追加。否决：截断需要重写，部分写入的尾行需要额外修复逻辑，收益只在大文件时显现。
- 读取损坏时返回带文件路径的错误给活动页；`mutate` 写入时遇到损坏文件，把损坏文件改名为 `.corrupt-<ts>` 后从空列表开始，保证后续操作不被阻塞（spec：记录损坏不阻止操作）。
- 删除项目时在配置保存路径中一并删除该文件。

### D5. 前端结构

- 新增 `src/features/activity/ActivityPage.tsx`：左栏列表（TanStack Query 读取持久化记录 + 运行时内存中的当前操作），右栏详情（命令分步，失败展开）。
- `runtime.ts` 的日志存储改为按 `op` → `cmd` 分组的内存结构，保留本次运行内的输出，总行数上限沿用 2000，超出时丢弃最早操作的输出（摘要不受影响）。
- `LogPanel` 抽屉删除；`StatusBar` 显示当前操作 + 当前命令，可点击；`Toasts` 错误提示加“查看日志”。导航 `nav.ts` 的 `Page` 增加 `activity`，`resolvePage` 两种角色均允许。
- 复制：在前端由摘要 + 内存输出拼出纯文本；文本来源均已在后端脱敏。

### D6. 视觉：Stitch 先行

在 Stitch 项目 `2503724587424962776` 中使用设计系统 GOS Desktop 新建“活动”页（浅色与深色各一，含：列表日期分组、四种结果状态、失败操作详情、重启后“原始输出不可用”提示、运行中操作），以及状态栏运行中状态。下载 HTML/PNG 为 `design/stitch/11-activity.*`（失败详情）、`11-activity-dark.*`（深色，重启后的推送记录）与 `11-activity-running.*`（运行中与状态栏），更新 `design/stitch/README.md` 的页面表与日志令牌说明。前端实现以该稿为准，颜色只用 `theme.css` 语义变量；若稿中出现表外颜色，映射到最接近的现有令牌，不新增令牌，除非 README 同步登记。

## Risks / Trade-offs

- [`mutate` 签名变化波及 12 个调用点与工作区 `run`] → 一次性机械修改，由编译器保证不遗漏。
- [命令结束事件在超时 / 取消路径上漏发] → `Exit` 在 `exec_command_prepared` 的统一出口发出，测试覆盖成功、非零退出、取消三种情况。
- [错误信息含本地路径，持久化后留在配置目录] → 与配置文件同目录、同权限；路径不属于凭据，不额外处理。凭据由现有 `redact` 处理，并加测试断言记录文件不含令牌。
- [内存输出上限导致长操作早期输出被丢弃] → 只丢弃更早操作的输出；当前操作不截断。
- [Stitch 稿与实现偏离] → 实现完成后按 `design/stitch/` 对照验收，偏离处更新稿或实现之一。

## Migration Plan

无数据迁移：首次启动时活动记录为空。旧版本无活动文件，回退到旧版本时新增的 `activity/` 目录被忽略。
