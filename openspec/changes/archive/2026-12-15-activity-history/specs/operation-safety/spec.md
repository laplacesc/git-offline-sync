## MODIFIED Requirements

### Requirement: 操作日志
每个修改操作的 Git 与 ovnfs 命令、输出、每条命令的退出码与耗时以及操作结果 SHALL 实时推送到界面，并标注所属操作；日志、错误信息与持久化的操作摘要中的 URL 凭据、令牌 MUST 被脱敏。用户 SHALL 能复制单个操作的日志。

#### Scenario: 地址中包含令牌
- **WHEN** GitLab 地址为 `https://oauth2:abc123@git.example.com/x.git`
- **THEN** 日志中显示为 `https://***@git.example.com/x.git`

#### Scenario: 持久化摘要脱敏
- **WHEN** 推送到 `https://oauth2:abc123@git.example.com/x.git` 后重启应用查看该次推送
- **THEN** 摘要中的命令行与错误信息显示为 `https://***@git.example.com/x.git`，记录文件中不含 `abc123`
