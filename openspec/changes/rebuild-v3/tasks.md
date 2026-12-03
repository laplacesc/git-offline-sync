# Tasks

## 1. 脚手架与清理

- [x] 1.1 在当前仓库创建 `v3` 分支，删除 v2 的 `src/**`、`tests/**`、`src-tauri/src/**`、`src-tauri/tests/**` 业务代码（保留 `src-tauri/src/core/git.rs` 与 `storage.rs` 作为迁移来源），版本号改为 3.0.0，并验证 `pnpm check:version` 通过
- [x] 1.2 按 design D1 建立 Rust 模块骨架与 `AppError`，接入 `tauri-specta` 生成 `src/bindings.ts`，并验证 `cargo test export_bindings` 生成的文件与提交一致（不兼容时按 design 风险项改用 `ts-rs`）
- [x] 1.3 调整 `tauri.conf.json`、`tauri.windows*.conf.json` 与 `capabilities/`：删除 `desktop-caption` 能力并让 Windows 使用系统标题栏，保留 updater、process、dialog、opener、window-state，并验证 `pnpm tauri build --debug` 在 macOS 上能打包
- [x] 1.4 更新 `AGENTS.md` 技术栈约定（Radix + 本地组件、生成绑定、Stitch 设计基准），并验证文档中的命令可按原样执行

## 2. 底层原语

- [x] 2.1 迁移 `core/git/runner`（参数数组、取消、进程树超时、`GIT_TERMINAL_PROMPT=0`、日志事件、脱敏），并验证保留的超时/进程树/脱敏单元测试通过
- [x] 2.2 实现 `core/git/refs`（引用快照、CAS 事务、HEAD 锁定）与 `core/git/bundle`（create/verify/list-heads/unbundle/对象格式），并验证 `src-tauri/tests/safety.rs` 中“外部修改引用导致事务整体失败”用例通过
- [x] 2.3 迁移 `core/store`（原子写、备份、损坏报错、进程锁、Journal），并验证双进程锁与损坏文件用例通过

## 3. 同步包（sync-package）

- [x] 3.1 实现 v3 `Manifest`（`deny_unknown_fields`、format 3、引用与对象 ID 校验、命名规则、包身份），并验证 `tests/package.rs` 覆盖 v2 清单拒绝、非法引用、重复引用
- [x] 3.2 实现载荷冻结副本 + 大小/SHA-256 校验与原子发布（暂存、Journal、拒绝覆盖、恢复），并验证截断文件、同名文件、发布后记录前中断三个场景
- [x] 3.3 实现包列表与分类（缺少清单、格式不兼容、按角色区分），并验证分类单元测试

## 4. 内网导出（intranet-export）

- [x] 4.1 实现建立镜像与导出前拉取（含 prune、目录非空拒绝），并验证 `tests/intranet_export.rs` 对本地 bare“GitLab”建镜像与拉取失败中止
- [x] 4.2 实现全量/增量导出、只有引用变化回退全量、无变化不导出、身份不一致拒绝、记录缺失开始新序号组，并验证每个 spec 场景各有一条测试
- [x] 4.3 暴露内网导出与状态 commands，并验证生成的绑定包含这些命令与类型

## 5. 外网导入（extranet-import）

- [x] 5.1 实现外网镜像创建/标记、对象格式检查、导入（unbundle → 校验 → CAS 替换 → HEAD 修复 → 最后写记录），并验证 `tests/extranet_import.rs` 的首包必须全量、缺对象不改引用、快照删除分支
- [x] 5.2 实现 `classify` 与 `ImportConfirmation`（跳号、回退、新序号组、绑定导入前状态），并验证核心层拒绝未确认的新序号组与过期确认
- [x] 5.3 实现开发仓库克隆、身份写入、推送禁用与同步（origin 校验、只更新远程跟踪与标签、prune），并验证有未提交修改时本地分支与文件不变、origin 指向无关仓库时拒绝
- [x] 5.4 暴露外网导入/队列/开发仓库 commands，导入后自动同步且失败单独报告，并验证对应测试

## 6. 外网工作区（dev-workspace）

- [x] 6.1 实现工作区记录、名称校验、`WorkspaceBackend` 与 worktree 后端（创建/状态/删除/失效清理），并验证 `tests/workspace.rs` 的 worktree 场景
- [x] 6.2 实现 `ovnfs.rs` 适配（版本检测、`new/ls/rm --json` 解析）与 ovnfs 后端（创建、刷新 origin、未收回计数、收回 fetch+CAS、强制删除确认），并验证 ovnfs 场景测试（未安装时跳过并输出原因）与 JSON 解析单元测试
- [x] 6.3 暴露工作区 commands（含打开目录/终端），并验证绑定生成

## 7. 回传导出（return-export）

- [x] 7.1 实现可回传分支列表（新提交数、基准、所属工作区、未收回标记）与回传导出（排除 `origin/*`、基准记录、镜像分配回传序号、未提交修改提醒），并验证 `tests/return_flow.rs` 的导出场景
- [x] 7.2 暴露回传导出 commands，并验证两个工作区连续导出序号不重复

## 8. 内网接收与推送（return-intake / push-confirmation）

- [x] 8.1 实现工作仓库克隆、接收校验（类型、身份、完整性、自动 fetch 一次补依赖）、`review/<seq>/<name>` 事务接收与接收记录、幂等、序号提醒，并验证 `tests/return_flow.rs` 接收场景
- [x] 8.2 实现快进本地分支（未检出/检出且干净/分叉拒绝/有修改拒绝）与清理接收分支，并验证对应测试
- [x] 8.3 迁移推送计划与执行（`FrozenRemote`、配置校验、非快进门控、执行前重校验、显式 lease、结果核实、推送状态记录），并验证 `tests/push.rs` 对本地 bare 远端的成功、过期计划、非快进、取消后核实
- [x] 8.4 暴露接收与推送 commands，并验证绑定生成

## 9. 应用配置与外壳后端（app-shell / app-update）

- [x] 9.1 实现 `config.v3.json`（项目 CRUD、核心层校验、目录互斥、上次项目、Git 路径）、v2 配置检测提示与环境检测（Git、ovnfs），并验证配置校验单元测试
- [x] 9.2 实现全局单一修改操作槽、取消命令与日志事件（带操作 ID），并验证并发拒绝测试

## 10. Stitch 设计

- [x] 10.1 在 Stitch 创建项目与设计系统（浅色/深色、状态色、字体、圆角、密度），并验证 `stitch list_design_systems` 能取回
- [x] 10.2 生成内网概览、内网回传、外网概览、工作区、回传导出、设置、导入确认、推送确认、首次引导/空状态页面，并把每屏 HTML 与截图下载到 `design/stitch/`，验证文件齐全
- [x] 10.3 按用户授权完成设计评审：对齐 Stitch 页面、规格与实现，删除设计稿中的无数据支撑内容，补齐“显示全部分支”“先收回”、首次角色引导和 Git 重新检测，并验证浏览器对照与相关测试

## 11. 前端实现

- [x] 11.1 建立 `src/styles/theme.css`（来自 Stitch token）、本地字体、`src/ui` 基础组件（Button、Dialog、Select、Tabs、Tooltip、Toast、Badge、Table、Input、Checkbox、ScrollArea），并验证组件单测覆盖键盘与焦点
- [x] 11.2 实现应用外壳：项目切换、按角色导航、主题、日志面板、`useOperation`、react-query，并验证导航与单飞测试
- [x] 11.3 实现设置页（项目编辑、环境检测、更新面板迁移自 `updater.ts`），并验证配置错误展示与更新状态测试
- [x] 11.4 实现内网概览与回传页（导出、接收、快进、推送确认对话框、清理），并验证推送非快进门控与结果展示测试
- [x] 11.5 实现外网概览（导入队列、导入确认引用变化、开发仓库同步）、工作区页、回传导出页，并验证分类展示与确认门控测试
- [x] 11.6 在浏览器中按 Stitch 截图逐页对照（mock IPC），并记录差异已修复

## 12. 文档、构建与集成验收

- [x] 12.1 重写 `README.md`（工作流、数据安全边界、v2 升级步骤）与 `docs/releases/v3.0.0.md`，并验证文档中的命令与界面名称一致
- [x] 12.2 更新 `scripts/` 与 `.github/workflows/build.yml`（绑定检查、测试、双平台打包、`latest.json`），并验证 `pnpm test:release` 与 workflow 本地语法检查通过
- [x] 12.3 运行 `tests/e2e.rs` 完整循环、`cargo clippy -- -D warnings`、`pnpm test`、`pnpm build`，全部通过
- [x] 12.4 在 macOS 与 Windows 原生应用中按 specs 场景手动验收（含 ovnfs 工作区、自动更新从 v2.1.21 升级），并记录结果

## Workflow follow-up

- 合入 `v3` 分支并发布 3.0.0。
- 在项目审查通过后归档该变更。
