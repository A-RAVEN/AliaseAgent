## ADDED Requirements

### Requirement: 外部音乐生成配置与作业控制的移动端只读边界

`check_mobile` 白名单 MUST 不纳入外部音乐生成配置写入/探测与作业写操作（`music.generation.config.save`、`music.generation.probe`、`music.plan`、`music.generate`、`music.generation.cancel`、`music.generation.recover`），配对移动端调用上述方法 SHALL 按桌面独占约定统一返回 `-32601`；`config.get` 与 `music.generation.catalog` 对配对移动端响应 MUST 脱敏隐藏本机内部端点 `baseUrl` 与凭据字段，仅保留公开配置摘要与能力声明。

#### Scenario: 配对移动端查看设置页与含音乐生成记录的群聊

- **WHEN** 配对移动端打开设置页、查询 `config.get`/`music.generation.catalog` 或尝试调用桌面独占音乐生成写 RPC
- **THEN** 设置页不展示外部音乐生成配置表单；只读查询响应不含内部 `baseUrl` 或凭据字段；所有写/提交/取消/恢复 RPC 均返回 `-32601`，群聊仅只读展示公开状态与已公开音频
