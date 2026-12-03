# push-confirmation Specification

## Purpose

内网端把接收分支或本地分支推送到 GitLab 前，先冻结推送计划并展示提交与目标，经用户确认后以显式 lease 执行，并核实远程的实际结果。

## Requirements

### Requirement: 推送目标
推送接收分支 `review/<序号>/<原分支名>` 时，目标 SHALL 为 `refs/heads/<原分支名>`；推送其他本地分支时，目标为同名远程分支。推送 MUST 使用工作仓库 `origin` 的唯一推送地址，`origin` 有多个地址、配置了 push refspec 或地址指向外网镜像时 MUST 拒绝。

#### Scenario: 推送接收分支
- **WHEN** 用户推送 `review/7/feature/a`
- **THEN** 推送计划的目标为 GitLab 上的 `refs/heads/feature/a`

#### Scenario: origin 配置了 push refspec
- **WHEN** 工作仓库存在 `remote.origin.push` 配置
- **THEN** 系统拒绝准备推送并说明原因

### Requirement: 冻结推送计划
准备推送时，系统 SHALL 查询远程目标的当前提交，生成推送计划：源提交、目标引用、脱敏后的远程地址、远程当前提交、待推送提交列表（远程不存在时相对其基准分支）、是否为非快进。计划 SHALL 只保存在应用内存中，执行一次后失效。

#### Scenario: 查看推送计划
- **WHEN** 用户点击“推送”
- **THEN** 确认对话框列出目标分支、远程地址和每个待推送提交的摘要、作者、时间

### Requirement: 非快进需单独确认
远程目标不是源提交的祖先时，计划 MUST 标为非快进；只有用户在确认对话框中明确选择“覆盖远程（force-with-lease）”后才能执行。

#### Scenario: 远程已有他人的新提交
- **WHEN** GitLab 上 `feature/a` 已有本地没有的提交
- **THEN** 对话框警告将覆盖远程，未勾选覆盖时“推送”按钮不可用

### Requirement: 执行前重新校验
执行时，系统 MUST 重新校验：源分支提交、`origin` 地址与相关推送配置、远程目标提交均与计划一致；任一不同时拒绝并要求重新准备。推送 MUST 以计划中的远程提交作为显式 lease，远程目标在计划后被删除或移动时推送失败；推送 MUST NOT 附带标签或子模块。

#### Scenario: 确认期间源分支被修改
- **WHEN** 计划生成后，用户在终端中向源分支追加了提交
- **THEN** 执行被拒绝，提示“计划已过期，请重新检查”

### Requirement: 核实推送结果
推送命令结束后（包括失败、取消或超时），系统 SHALL 使用新的有界超时重新查询远程目标：等于源提交时报告成功；否则报告“结果未知”并显示远程当前状态与脱敏后的 Git 输出。

#### Scenario: 推送中途取消
- **WHEN** 用户在推送过程中取消，而服务器已接受更新
- **THEN** 系统核实到远程等于源提交，报告推送成功

#### Scenario: 网络中断导致无法核实
- **WHEN** 推送后无法连接远程
- **THEN** 系统报告“结果未知，推送可能已生效”，不把它当作失败重试

### Requirement: 推送后状态
接收分支推送成功后，对应接收记录 SHALL 标记该分支为“已推送”，并提供清理接收分支的入口。

#### Scenario: 推送成功
- **WHEN** `review/7/feature/a` 推送成功
- **THEN** 回传页中该分支显示“已推送”与“清理”按钮
