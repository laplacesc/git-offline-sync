# Spec Delta

## ADDED Requirements

### Requirement: 在已打开的终端窗口中新建标签页
所选终端为 Tern 或 WezTerm 且该终端已在运行时，“在终端中打开” SHALL 在已打开的窗口中新建以目标目录为工作目录的标签页。终端未运行或新建标签页失败时，系统 SHALL 改用新开窗口的方式在同一终端中打开；两种方式都失败时 MUST 按“选择终端”的规则提示终端名称与原因。其他终端的打开方式不变。

#### Scenario: Tern 已在运行
- **WHEN** 设置选择 Tern，Tern 已有打开的窗口，用户对工作区选择“在终端中打开”
- **THEN** Tern 在已打开的窗口中新建标签页，工作目录为该工作区目录，不新开窗口

#### Scenario: Tern 未运行
- **WHEN** 设置选择 Tern，Tern 没有运行，用户选择“在终端中打开”
- **THEN** Tern 启动并打开以该目录为工作目录的窗口

#### Scenario: WezTerm 已在运行
- **WHEN** 设置选择 WezTerm，WezTerm 已有打开的窗口，用户选择“在终端中打开”
- **THEN** WezTerm 在已打开的窗口中新建标签页，工作目录为目标目录
