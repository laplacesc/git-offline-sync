## ADDED Requirements

### Requirement: 复制分支名
回传分支列表中每个分支名后 SHALL 提供一个复制按钮，点击后把完整分支名写入剪贴板，并提示复制成功或失败。点击复制按钮 MUST NOT 改变该行的选中状态。分支名文字 SHALL 可被手动选中。

#### Scenario: 复制待回传分支名
- **WHEN** 用户点击 `hotfix/648383` 后的复制按钮
- **THEN** 剪贴板内容为 `hotfix/648383`，界面提示“已复制分支名”，该行勾选状态不变

#### Scenario: 键盘复制
- **WHEN** 用户用 Tab 聚焦到复制按钮并按 Enter
- **THEN** 剪贴板内容为对应分支名
