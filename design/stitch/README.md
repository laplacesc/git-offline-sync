# Git 离线同步 v3 — Stitch 设计稿

- Stitch 项目：**Git 离线同步 v3**，项目 ID `2503724587424962776`（`projects/2503724587424962776`），设备类型 DESKTOP
- 设计系统：**GOS Desktop**（`assets/6577234191427609110`）：Inter / ROUND_EIGHT / 主色种子 `#2563EB` / NEUTRAL 中性色 `#71717A`
- 画布：应用窗口 1200×760，居中显示。大多数截图为 2560×2048，回传导出页为 5120×4096。

## 页面

| 文件 | 页面 | Stitch 页面 ID |
|---|---|---|
| `01-intranet-overview.html/.png` | 内网概览 | `fc65c658c1d942cda91c2d1120e6bc80` |
| `02-intranet-returns.html/.png` | 内网回传 | `7915e8b38631438f8c7e9b2328722742` |
| `03-extranet-overview.html/.png` | 外网概览 | `650d287f95984797b0ca08e78ff288fe` |
| `03-extranet-overview-dark.html/.png` | 外网概览（深色） | `5a7ed3135b6d402e9b34c9a72a406c52` |
| `04-workspaces.html/.png` | 外网工作区 + 新建工作区对话框 | `7b5d9222643b4b9ab7506cd16e429257` |
| `05-return-export.html/.png` | 外网回传导出 | `694debd955bf433db20a75043f9f8048` |
| `06-settings.html/.png` | 设置 | `f6cb6ebffe58455a911ea13a8dec53e3` |
| `07-import-confirm.html/.png` | 导入确认对话框 | `4e53dea585fa4ba28dfec4b2341eac0f` |
| `08-push-confirm.html/.png` | 推送确认对话框 | `1557ffaa9438426caa79d4b1f647c0e9` |
| `09-onboarding.html/.png` | 首次引导 + 未找到 Git | `3d0324beba2340efad30e38d65aa0d1f` |
| `10-app-icon.html/.png` | 应用图标设计稿（三个方案） | `fc9a9ef14370492cb51c13b8313da67a` |
| `11-activity.html/.png` | 活动页：失败操作详情（变更 `activity-history`） | `61103238f4aa4b5e993c6adcc767d8ae` |
| `11-activity-dark.html/.png` | 活动页（深色）：重启后的推送记录与业务结果 | `3c551e64188b41c780bad283bb0fcba1` |
| `11-activity-running.html/.png` | 活动页：运行中操作、实时输出与状态栏 | `e86b77bfdd504024aa4ec0465b1967af` |

Stitch 项目里还留有每个页面较早的版本。上表列出的是最终版本，也就是这里下载的版本。

2026-12-03：页面 01–09（含外网概览深色版）按应用实现对齐；应用图标未改动。

## 应用图标

采用 `10-app-icon` 中的方案二「Bundle 封包 · Git 拓扑」：蓝色渐变圆角方块上是一个等轴测包装盒，正面画着 Git 提交图，外圈是双向同步箭头。

- 源文件在 `assets/icon/`：`app-icon.svg` 用于 macOS，四周留出阴影空间；`app-icon-windows.svg` 用于 Windows 和 Linux，满版铺开；两个 `-small.svg` 是 32px 及以下用的简化版（取自设计稿的 64px 简化稿，去掉了轨道、提交图和封签，小尺寸下也能看清）。
- `src-tauri/icons/` 下的 PNG、`icon.ico` 和 `icon.icns` 都由这四个 SVG 渲染得到：32px 及以下用简化版，更大的尺寸用完整版。

## 设计令牌

下表为应用的设计令牌。对比本次下载 HTML 的 `tailwind.config`，除下文注明的日志令牌外，其余表内令牌与原稿一致。

### 颜色

| 令牌（Tailwind key） | 用途 | 浅色 | 深色 |
|---|---|---|---|
| `app` | 应用 / 主内容背景 | `#FAFAFA` | `#09090B` |
| `sidebar` | 侧边栏、标题栏背景 | `#F4F4F5` | `#18181B` |
| `card` | 卡片、对话框表面 | `#FFFFFF` | `#18181B` |
| `muted` | 弱化表面、表头、悬停 | `#F4F4F5` | `#27272A` |
| `border` | 默认 1px 边框 | `#E4E4E7` | `#27272A` |
| `border-strong` | 输入框 / 强调边框 | `#D4D4D8` | `#3F3F46` |
| `fg` | 主要文字 | `#18181B` | `#FAFAFA` |
| `fg-secondary` | 次要文字、标签 | `#52525B` | `#A1A1AA` |
| `fg-muted` | 提示、占位、已失效内容 | `#A1A1AA` | `#71717A` |
| `accent` | 主按钮、激活导航、链接 | `#2563EB` | `#3B82F6` |
| `accent-hover` | 主按钮悬停 | `#1D4ED8` | `#60A5FA` |
| `accent-subtle` | 强调色浅底（选中行、徽标） | `#EFF6FF` | `#172554` |
| `on-accent` | 强调色上的文字 | `#FFFFFF` | `#FFFFFF` |
| `success` | 成功文字 / 图标（已同步、已推送、新增） | `#16A34A` | `#22C55E` |
| `success-bg` | 成功底色 | `#F0FDF4` | `#052E16` |
| `warning` | 警告（需确认、未提交修改、stderr） | `#D97706` | `#F59E0B` |
| `warning-bg` | 警告底色 | `#FFFBEB` | `#451A03` |
| `error` | 错误（缺口、删除、同步失败） | `#DC2626` | `#EF4444` |
| `error-bg` | 错误底色 | `#FEF2F2` | `#450A0A` |
| `info` | 信息 | `#0284C7` | `#38BDF8` |
| `info-bg` | 信息底色 | `#F0F9FF` | `#082F49` |
| `log-bg` | 日志面板背景 | `#F4F4F5` | `#09090B` |
| `log-fg` | 日志 stdout 文字 | `#27272A` | `#D4D4D8` |
| `log-muted` | 日志时间戳、info 行 | `#52525B` | `#A1A1AA` |
| `log-warning` | 日志 stderr 行 | `#B45309` | `#F59E0B` |
| `log-error` | 日志 error 行 | `#B91C1C` | `#EF4444` |

日志行配色：命令 `text-accent`，stdout 用 `text-log-fg`，stderr 用 `text-log-warning`，error 用 `text-log-error`，info 与时间戳用 `text-log-muted`（每类在两种主题下对比度均不低于 4.5:1）。

部分浅色稿直接使用浅色表面类，而不是日志令牌：`02`、`04`、`05`、`06`、`08` 的 HTML 仍声明旧值 `log-bg: #18181B`、`log-fg: #E4E4E7`；`01`、`02`、`03`（浅色）、`04`、`05`、`06`、`08` 未声明 `log-muted`、`log-warning`、`log-error`。实现以表中值为准。

对话框遮罩：`bg-black/40`（`rgba(0,0,0,0.4)`）。
macOS 红绿灯：`#FF5F56`（描边 `#E0443E`）、`#FFBD2E`（描边 `#DEA123`）、`#27C93F`。

### 字体

| 令牌 | 字体栈 |
|---|---|
| `font-sans` | `'Inter', 'PingFang SC', 'Microsoft YaHei', sans-serif` |
| `font-mono` | `'JetBrains Mono', ui-monospace, monospace`（路径、SHA、分支名、文件名、日志） |

字重（各文件 class 用量）：`font-medium` 500（主要）、`font-semibold` 600（标题）、`font-normal` 400，`font-bold` 700 很少用。

### 字号

| 令牌（`text-*`） | 字号 / 行高 | 用途 |
|---|---|---|
| `caption` | 11px / 16px | 徽标、表格辅助信息、提示 |
| `label` | 12px / 16px | 表单标签、表头、日志行 |
| `body` | 13px / 20px | 正文、表格单元格 |
| `emphasis` | 14px / 20px | 按钮、强调文字 |
| `title` | 16px / 24px | 卡片 / 对话框标题 |
| `page` | 20px / 28px | 页面标题 |

部分 HTML 仍有零星的 `text-[Npx]`，主要是 9–18px 的图标尺寸。实现时应映射到上表。

### 圆角

| 令牌 | 值 | 用途 |
|---|---|---|
| `rounded-sm` | 4px | 小标签 |
| `rounded`（DEFAULT） | 6px | 按钮、徽标 |
| `rounded-lg` | 8px | 卡片、对话框、输入框 |
| `rounded-full` | 9999px | 状态圆点、开关、药丸形徽标 |

### 间距与尺寸

- 基于 Tailwind 默认的 4px 网格。用量最多的依次为 `2`=8px、`3`=12px、`1`=4px、`1.5`=6px、`0.5`=2px、`4`=16px、`2.5`=10px、`6`=24px。
- 间距档位：4 / 8 / 12 / 16 / 20 / 24 / 32px。
- 窗口：1200×760（`w-[1200px] h-[760px]`）。
- 标题栏 / macOS 拖拽区：28px（`h-7`）。
- 侧边栏宽度：220px（`w-[220px]`）。
- 日志面板高度：140px（`h-[140px]`）。变更 `activity-history` 实施后取消底部日志面板，日志改在活动页（`11-activity*`）显示；`log-*` 令牌用于活动页的输出区域。
- 状态栏高度：28px（`h-7`）。
- 表格行：36px（`h-9`）。按钮：32px（`h-8`），小按钮 28px（`h-7`）。
- 对话框宽度：600px（导入确认）、640px（推送确认）、520px（新建工作区）。
- 阴影：卡片不加阴影或用 `shadow-sm`；对话框用 `shadow-xl` / `shadow-2xl`。

## 已知偏差

- `02-intranet-returns` 的列表文件名在截图中被截断。
- `04-workspaces` 在标题旁及下方重复显示工作区根目录；`EXTRANET` 标签放在了主工作区行，而不是页标题旁。
- `05-return-export` 的截图为 5120×4096，窗口外留白较多。
- `06-settings` 的提交身份控件没有分别显示「姓名」「邮箱」标签；折叠日志标题旁显示了 `terminal` 图标的文本；HTML `<title>` 仍为 `GOS 离线同步 v3.2.0`（窗口内不显示，产品版本以应用为准）。
- `08-push-confirm` 的背景页仍显示旧版回传详情中的 SHA 和分支处理状态。
- `11-activity*` 的部分表面色由 Stitch 主题生成，与上表略有出入（深色稿卡片比 `card` 略亮，窗口外背景偏紫）。实现映射：“执行中”徽标用 `accent`/`accent-subtle`，“推送未确认”用 `warning`，“已取消”用 `fg-muted`。
- 以上偏差只影响示例呈现，不新增产品功能；实现按应用规格与本表令牌验收。
