# operation-safety Specification

## Purpose

为所有会修改仓库、同步记录或传输目录的操作提供共同的安全边界：并发互斥、取消与超时、未提交修改保护、原子引用与文件写入、命令日志与凭据脱敏。

## Requirements

### Requirement: 同一时刻只有一个修改操作
应用内同一时刻 SHALL 只运行一个修改操作；查询操作不受限制。另有一个修改操作在运行时，新的修改请求 MUST 被拒绝，界面 SHALL 禁用对应按钮并显示正在运行的操作。

#### Scenario: 导入时点击导出
- **WHEN** 外网正在导入更新包，用户点击导出回传
- **THEN** 导出按钮不可用，提示“正在导入”

### Requirement: 跨进程仓库锁
对同一个镜像、工作仓库或开发仓库的修改操作 MUST 持有该仓库的进程间锁；另一个应用实例已持有时 MUST 立即拒绝。进程异常退出后锁 MUST 自动释放。

#### Scenario: 两个应用实例同时导入
- **WHEN** 两个应用实例同时对同一个外网镜像执行导入
- **THEN** 后开始的实例立即失败，提示仓库正被另一个操作使用

### Requirement: 取消与超时
运行中的修改操作 SHALL 可被用户取消；单条 Git 命令 SHALL 有超时（默认 30 分钟）。取消或超时 MUST 终止该命令的整个进程树，并且操作中尚未开始的后续命令 MUST NOT 再启动。

#### Scenario: 取消大仓库导出
- **WHEN** 用户在 Bundle 生成过程中点击取消
- **THEN** Git 进程及其子进程被终止，操作显示“已取消”，没有发布任何包

### Requirement: 引用修改原子化
任何一次操作对引用的批量修改 SHALL 在一次 Git 引用事务中完成，并以操作开始时观察到的旧值作为前置条件；任一前置条件不成立时 MUST 不修改任何引用。

#### Scenario: 外部程序在导入期间修改了镜像分支
- **WHEN** 导入校验期间另一个程序移动了镜像中的某个分支
- **THEN** 引用事务失败，镜像中的所有引用保持导入前的状态

### Requirement: 状态文件原子写
同步记录与应用配置 SHALL 通过同目录临时文件加重命名的方式写入，并保留上一份有效内容的备份。读取到损坏文件时 MUST 报错并说明文件位置；同步记录 MUST NOT 自动回退到备份。

#### Scenario: 同步记录损坏
- **WHEN** 外网镜像中的同步记录不是有效 JSON
- **THEN** 导入被拒绝，提示文件已损坏及其路径与备份位置，不覆盖该文件

### Requirement: 不触碰未提交修改
除用户显式确认的工作区删除外，任何操作 MUST NOT 修改、丢弃或覆盖工作树与暂存区中的未提交修改；需要修改工作树的步骤（快进检出的分支）在存在未提交修改时 MUST 拒绝。

#### Scenario: 快进检出分支前检查
- **WHEN** 需要快进的分支所在工作树有未跟踪或已修改的文件
- **THEN** 操作被拒绝并列出这些文件

### Requirement: Git 调用方式
系统 SHALL 以参数数组方式调用 Git 和 ovnfs，不经过 shell；SHALL 禁止 Git 交互式凭据提示，需要凭据时依赖系统凭据助手。系统 SHALL 允许在设置中指定 Git 可执行文件路径，并在启动时显示 Git 版本。

#### Scenario: 路径包含空格和中文
- **WHEN** 镜像目录为 `D:\同步 目录\mirror`
- **THEN** 所有操作正常执行

#### Scenario: 凭据缺失
- **WHEN** GitLab 需要凭据而系统凭据助手没有保存
- **THEN** 命令立即失败并提示配置凭据，不会挂起等待输入

### Requirement: 操作日志
每个修改操作的 Git 与 ovnfs 命令、输出、每条命令的退出码与耗时以及操作结果 SHALL 实时推送到界面，并标注所属操作；日志、错误信息与持久化的操作摘要中的 URL 凭据、令牌 MUST 被脱敏。用户 SHALL 能复制单个操作的日志。

#### Scenario: 地址中包含令牌
- **WHEN** GitLab 地址为 `https://oauth2:abc123@git.example.com/x.git`
- **THEN** 日志中显示为 `https://***@git.example.com/x.git`

#### Scenario: 持久化摘要脱敏
- **WHEN** 推送到 `https://oauth2:abc123@git.example.com/x.git` 后重启应用查看该次推送
- **THEN** 摘要中的命令行与错误信息显示为 `https://***@git.example.com/x.git`，记录文件中不含 `abc123`
