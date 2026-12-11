## ADDED Requirements

### Requirement: 复制分支名
内网回传页中，接收记录的原分支名和接收分支、回传包预览中的分支名后 SHALL 各提供一个复制按钮，点击后把完整分支名写入剪贴板并提示结果。接收分支已清理而显示为“—”时 MUST NOT 提供复制按钮。分支名文字 SHALL 可被手动选中。

#### Scenario: 复制接收分支
- **WHEN** 回传 #7 的 `feature/a` 被接收为 `review/7/feature/a`，用户点击接收分支后的复制按钮
- **THEN** 剪贴板内容为 `review/7/feature/a`，界面提示“已复制分支名”

#### Scenario: 接收分支已清理
- **WHEN** `review/7/feature/a` 已被清理
- **THEN** 接收分支列显示“—”，没有复制按钮；原分支名 `feature/a` 仍可复制

#### Scenario: 复制失败
- **WHEN** 系统拒绝写入剪贴板
- **THEN** 界面提示“无法复制”及原因
