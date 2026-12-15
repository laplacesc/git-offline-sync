# Tasks

## 1. Stitch 视觉稿

- [x] 1.1 在 Stitch 项目 `2503724587424962776`（设计系统 GOS Desktop）生成“活动”页浅色稿：左栏按日期分组的操作列表（成功 / 失败 / 已取消 / 推送未确认 四种状态、业务摘要、耗时、“全部 / 失败”切换），右栏失败操作详情（命令分步、失败命令展开、退出码、复制按钮），导航含“活动”，底部状态栏显示运行中操作与当前命令；验证：Stitch 中可见该页面且覆盖上述元素
- [x] 1.2 生成同页深色稿，并补充两种状态变体：重启后“原始输出仅在当次运行中可见”的详情、运行中操作的实时输出；验证：Stitch 中可见对应页面或变体
- [x] 1.3 下载为 `design/stitch/11-activity.html/.png`、`11-activity-dark.html/.png`、`11-activity-running.html/.png`，更新 `design/stitch/README.md` 页面表与日志令牌说明（删除“日志面板”描述，登记新增令牌，若有）；验证：文件存在，README 表中列出两张稿及 Stitch 页面 ID

## 2. 后端事件模型

- [x] 2.1 `core::git`：`LogEvent` 增加 `op`、`cmd`，`LogKind` 增加 `Exit`（带退出码与耗时），在 `exec_command_prepared` 统一出口发出，覆盖成功、非零退出、超时、取消；ovnfs 命令同样发出；验证：`src-tauri` 单元测试断言四种路径各发一个 `Exit` 且命令序号递增
- [x] 2.2 `PushOutcome` 增加分支、推送前后提交与提交数（`Unknown` 带分支），在 `push::execute` 中从已取出的计划填充；验证：`src-tauri/tests/` 推送集成测试断言新字段值

## 3. 活动记录存储与 `mutate`

- [x] 3.1 新增 `core::activity`：`ActivityRecord`、`ActivityDetail`、`Outcome`（ok / failed / cancelled / unconfirmed），读写 `<config_dir>/activity/<project_id>.json`，最新在前、上限 500，损坏文件读取时报错带路径、写入时改名 `.corrupt-<ts>` 后重建；验证：单元测试覆盖追加、截断到 500、损坏读取报错、损坏后写入成功
- [x] 3.2 新增 `Summarize` trait，为 `ExportOutcome`、`ImportResult`、`IntakeOutcome`、`PushOutcome`、`ReturnExport`、`HarvestOutcome` 实现业务摘要，其余返回类型用默认空实现；验证：单元测试断言导出“无需同步”、导入含 `devSyncError`、推送未确认三种摘要
- [x] 3.3 `mutate` 增加 `project_id`，包裹 logger 收集命令，结束时写记录并在 `operationChanged` 中带 outcome 与记录 id；写盘失败只发错误日志不改变返回值；迁移 12 个调用点与 `workspace::run`；验证：`cargo test --manifest-path src-tauri/Cargo.toml` 通过，集成测试断言一次导出后记录文件含命令列表与业务摘要，且以含令牌的远程地址推送后文件不含令牌
- [x] 3.4 新增只读命令 `list_activity(project_id)`；删除项目时删除其活动文件；验证：测试断言查询不产生记录、删除项目后文件不存在
- [x] 3.5 运行 `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` 重新生成 `src/bindings.ts`；验证：`pnpm build` 类型检查通过

## 4. 前端活动页

- [x] 4.1 `runtime.ts`：日志存储改为按 `op` → `cmd` 分组，丢弃 `op` 为空的查询事件，总输出上限 2000 行且不截断当前操作；验证：`pnpm test` 中的 store 单元测试覆盖分组、查询丢弃与截断
- [x] 4.2 新增 `src/features/activity/ActivityPage.tsx`，按 `design/stitch/11-activity*` 实现列表、日期分组、结果状态、业务摘要、“全部 / 失败”切换与详情（失败命令自动展开、持久化记录显示“原始输出不可用”）；仅使用 `src/ui/` 组件与 `theme.css` 变量，保留键盘导航与 `role="log"` 语义；验证：组件测试覆盖失败展开与历史记录提示，`pnpm test` 通过
- [x] 4.3 复制单个操作日志（摘要 + 命令 + 本次运行输出）；验证：组件测试断言剪贴板文本内容
- [x] 4.4 导航加入“活动”（内网、外网），`nav.ts`/`resolvePage` 允许该页；删除 `LogPanel` 抽屉，`StatusBar` 显示当前操作与当前命令并可点击跳转；`Toasts` 失败提示加“查看日志”；验证：`pnpm test`、`pnpm build` 通过，`rg LogPanel src` 无残留抽屉引用

## 5. 集成验收

- [ ] 5.1 在 macOS 原生应用中执行一次导出、一次失败推送、一次取消，重启后核对活动页与 `design/stitch/11-activity*` 一致（浅色、深色），状态栏与“查看日志”跳转正确；验证：截图对照记录
- [ ] 5.2 在 Windows 原生应用中重复 5.1 的关键路径；验证：截图对照记录
- [ ] 5.3 `openspec validate activity-history --strict` 通过

## Workflow follow-up

- 验收后运行 `openspec archive activity-history`，确认 `app-shell`、`operation-safety` 主规格已更新、`activity-history` 规格已创建。
