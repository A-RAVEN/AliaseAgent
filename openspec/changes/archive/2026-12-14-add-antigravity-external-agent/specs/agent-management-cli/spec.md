## ADDED Requirements

### Requirement: 管理 CLI 可发现并操作 Antigravity
管理 CLI SHALL 在现有方法目录中说明已登记 Antigravity 和可选本地发现，沿用相同核心、模板、会话、群组、工具和取消入口。执行目标返回类型、模型要求、已知目录和建议工具，不暴露账号秘密。未请求新本地目标的旧调用不改变原本地发现语义。

#### Scenario: 无配置的本地发现
- **WHEN** 通过 `template.list` 同时请求 `includeLocalCodex` 和 `includeLocalAntigravity`，主机上两个命令都可用
- **THEN** 分别返回 `localCodex`、`localAntigravity` 与对应的 `executionTargets`，两者允许空模型。已登记 Antigravity 有独立条目且要求模型，不新增隐式配置

#### Scenario: 创建和核对
- **WHEN** CLI 从目标目录选择 Antigravity，保存并重读模板、创建单聊、添加为群成员、任命为群主并发起请求
- **THEN** 使用同一实例和资源 ID 可核对目标、工具、实际回复和调度状态。RPC 调用成功与模型任务终态可区分，命令帮助和示例与实际行为一致
