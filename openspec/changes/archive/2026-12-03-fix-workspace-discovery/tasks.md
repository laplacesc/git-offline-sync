# Tasks

## 1. 核心层打开路径

- [x] 1.1 在核心层实现项目路径范围校验（传输、镜像、内网工作仓库、开发仓库、工作区根目录及传入的工作区目录；两边 canonicalize 后判断包含），并用单元测试覆盖范围内文件、范围外路径、符号链接、不存在路径，`cargo test --lib` 通过
- [x] 1.2 新增 `open_path(projectId, path, reveal)` 命令（经 opener 的 `open_path` / `reveal_item_in_dir` 执行），`open_terminal` 增加 `projectId` 并使用同一校验；确认 `src-tauri/capabilities/default.json` 未授予 `opener:allow-open-path`，`cargo clippy --all-targets -- -D warnings` 无告警

## 2. 外部 ovnfs checkout

- [x] 2.1 `Checkout` 解析 `git` 字段；`workspace/ovnfs.rs` 的 `refresh` / `unharvested` / `harvest` 改为接收 `Target { label, dir, branch }`，临时引用基于 checkout ID；现有 `src-tauri/tests/workspace.rs` 全部通过
- [x] 2.2 `workspace::list` 合并外部 checkout（`git == true`、source 指向开发仓库、ID 不在记录中），`WorkspaceStatus` 改为 `kind` + `checkoutId`；在 `src-tauri/tests/workspace.rs` 用真实 ovnfs 验证：外部 checkout 出现一次、其他仓库的 checkout 不出现、应用创建的不重复
- [x] 2.3 工作区命令改用 `WorkspaceRef`（recorded 按名称，external 按 checkout ID 并重新核对 source）；外部 checkout 支持收回与刷新，删除被拒绝，分离 HEAD 收回报错；测试覆盖收回 2 个提交后开发仓库分支前进且工作树不变、分离 HEAD 拒绝、删除拒绝
- [x] 2.4 `occupant()` 与 `return_export` 纳入外部 checkout；测试覆盖已有分支被外部 checkout 检出时新建工作区被拒绝、回传分支列表标记外部 checkout 的未收回提交

## 3. 绑定与前端

- [x] 3.1 运行 `cargo test --manifest-path src-tauri/Cargo.toml --lib export_bindings` 重新生成 `src/bindings.ts`，`pnpm build` 通过
- [x] 3.2 `revealPath` 及其调用点（`src/features/shared.tsx`、`ExtranetOverview.tsx`、`Workspaces.tsx`、内网页面）改调 `commands.openPath` / `commands.openTerminal` 并传 `projectId`，错误以提示显示；移除前端对 `openPath` / `revealItemInDir` 的使用
- [x] 3.3 工作区页显示“外部”徽标，外部 checkout 只提供收回、刷新、打开、复制路径；在 `tests/` 增加前端测试：外部 checkout 无删除项、收回按 checkout ID 调用、打开目录调用 `open_path` 且失败时显示错误，`pnpm test` 通过

## 4. 日志面板跟随主题

- [x] 4.1 `src/styles/theme.css` 浅色主题 `--log-bg` / `--log-fg` 改为 `#f4f4f5` / `#27272a`，`src/app/LogPanel.tsx` 中写死的颜色改用语义 token；`design/stitch/README.md` token 表同步并注明与 Stitch 原稿的差异；`pnpm build` 通过
- [x] 4.2 在 `tests/` 增加前端测试：切换主题后日志面板保留已有日志；在浏览器中分别截取浅色与深色主题的日志面板，确认命令、stdout、stderr、error、info 行都清晰可读

## 5. 终端选择

- [x] 5.1 `src-tauri/src/core/config.rs` 增加 `terminal`（system / preset / custom，system 时不序列化），保存时校验 preset id 属于当前平台、custom 为存在的绝对路径；单元测试覆盖缺省读取为 system、system 不写入字段、非法 preset 与相对路径被拒绝，`cargo test --lib` 通过
- [x] 5.2 核心层实现预设表、检测（macOS：Terminal、iTerm2、Ghostty、Warp、WezTerm、Otty、Tern；Windows：Windows Terminal、PowerShell、命令提示符）和参数数组启动（custom 的 `{dir}` 替换或以目标目录为工作目录），新增 `terminal_options` 命令，`open_terminal` 使用所选终端、失败时报告终端名称与原因且不尝试其他终端；单元测试覆盖参数生成与 `{dir}` 替换，`cargo clippy --all-targets -- -D warnings` 无告警
- [x] 5.3 重新生成 `src/bindings.ts`；设置页“环境”卡片增加终端选择（系统默认、预设、未安装项禁用并标注、自定义路径与参数），保存错误内联显示；在 `tests/` 增加前端测试：未安装预设不可选、选择预设后保存的配置正确、打开终端失败时提示终端名称，`pnpm test` 通过
- [x] 5.4 在 `docs/releases/` 当前版本的发布说明中写明：选择了非默认终端后回滚到 v3.0.0 前需先改回“系统默认”

## 6. 集成验证

- [x] 6.1 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`、`pnpm test`、`pnpm build` 全部通过
- [x] 6.2 在 macOS 原生应用中，用本机 `ovnfs ls` 已有的 cloudtip checkout 验证：工作区页显示外部 checkout，文件管理器与终端能打开工作区目录和传输目录，收回提交后开发仓库分支前进
- [x] 6.3 在 macOS 原生应用中验证：浅色、深色、跟随系统三种主题下日志面板随之切换；终端设为 Tern 与系统默认时都能在目标目录打开；本机未安装的预设显示为未安装；Windows 上 Windows Terminal、PowerShell、命令提示符的验证另行记录结果
