# Git 离线同步 v3 — Stitch 设计稿

- Stitch 项目：**Git 离线同步 v3**，项目 ID `2503724587424962776`（`projects/2503724587424962776`），设备类型 DESKTOP
- 设计系统：**GOS Desktop**（`assets/6577234191427609110`）：Inter / ROUND_EIGHT / 主色种子 `#2563EB` / NEUTRAL 中性色 `#71717A`
- 画布：应用窗口 1200×760。截图按 2560×2048 渲染，窗口居中显示。

## 页面

| 文件 | 页面 | Stitch 页面 ID |
|---|---|---|
| `01-intranet-overview.html/.png` | 内网概览 | `4a7a8fdcbd7943ffac9ace6747ae5f54` |
| `02-intranet-returns.html/.png` | 内网回传 | `aa2bcb73eab9467db2aea64cdfc0066f` |
| `03-extranet-overview.html/.png` | 外网概览 | `baf1aa143c3c43eb9de4688437484276` |
| `03-extranet-overview-dark.html/.png` | 外网概览（深色） | `d0230ba13dc0449f90c0fec3c6631632` |
| `04-workspaces.html/.png` | 外网工作区 + 新建工作区对话框 | `a8c8c46066e240eab79b4ad19fdb5c12` |
| `05-return-export.html/.png` | 外网回传导出 | `461af7a674ce458a88bcf72367eabd30` |
| `06-settings.html/.png` | 设置 | `b91550f949504250800e878d661256ba` |
| `07-import-confirm.html/.png` | 导入确认对话框 | `57fd9ad6c2aa42b69ae718b2905b84d4` |
| `08-push-confirm.html/.png` | 推送确认对话框 | `226b7abf07fc47ad8c57b4d443f33308` |
| `09-onboarding.html/.png` | 首次引导 + 未找到 Git | `eb83e22c222e40b0958d336ef796e901` |
| `10-app-icon.html/.png` | 应用图标设计稿（三个方案） | `fc9a9ef14370492cb51c13b8313da67a` |

Stitch 项目里还留有每个页面较早的版本。上表列出的是最终版本，也就是这里下载的版本。

## 应用图标

采用 `10-app-icon` 中的方案二「Bundle 封包 · Git 拓扑」：蓝色渐变圆角方块上是一个等轴测包装盒，正面画着 Git 提交图，外圈是双向同步箭头。

- 源文件在 `assets/icon/`：`app-icon.svg` 用于 macOS，四周留出阴影空间；`app-icon-windows.svg` 用于 Windows 和 Linux，满版铺开；两个 `-small.svg` 是 32px 及以下用的简化版（取自设计稿的 64px 简化稿，去掉了轨道、提交图和封签，小尺寸下也能看清）。
- `src-tauri/icons/` 下的 PNG、`icon.ico` 和 `icon.icns` 都由这四个 SVG 渲染得到：32px 及以下用简化版，更大的尺寸用完整版。

## 设计令牌

下面的值均取自下载 HTML 中的 `tailwind.config`（`<script id="tailwind-config">`）。10 个文件使用同一套令牌名，9 个浅色页面的令牌值完全一致，深色页面使用下面的深色列。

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
| `log-bg` | 日志面板背景 | `#18181B` | `#09090B` |
| `log-fg` | 日志 stdout 文字 | `#E4E4E7` | `#D4D4D8` |

日志行配色：命令 `text-accent`，stdout 用 `text-log-fg`，stderr 用 `text-warning`，error 用 `text-error`，info 用 `text-fg-muted`。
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
- 日志面板高度：140px（`h-[140px]`）。
- 状态栏高度：28px（`h-7`）。
- 表格行：36px（`h-9`）。按钮：32px（`h-8`），小按钮 28px（`h-7`）。
- 对话框宽度：600px（导入确认）、640px（推送确认）。新建工作区约 480px。
- 阴影：卡片不加阴影或用 `shadow-sm`；对话框用 `shadow-xl` / `shadow-2xl`。

## 已知偏差

- `05-return-export` 的侧边栏是 `w-56`（224px），其他页面是 220px。实现时统一用 220px。
- 由 Stitch 生成的窗口标题栏写成 `v3.2.0`，设置页的当前版本是 3.0.0。以产品版本为准。
