## ADDED Requirements

### Requirement: 通用本地 OAuth 授权与系统凭据托管

核心 SHALL 提供通用本地连接器凭据托管（Windows 凭据管理器 `AliasAgent/<profile>/connector/<id>/*`，零明文落盘）与两套无 Client Secret 的标准本地授权流（OAuth Device Flow 与 `127.0.0.1` 临时端口 Loopback PKCE，校验 `state` 与 `S256` 并在完成/取消/超时后立即关闭监听）。所有管理 RPC（`connector.list`、`connector.status`、`connector.auth.start`、`connector.auth.poll`、`connector.auth.cancel`、`connector.revoke`）与等价 CLI（`aliasagent connector list|status|login|logout`）MUST 不入 `check_mobile` 白名单（配对移动端返回 `-32601`），绝不回显明文令牌，且 MUST 保持既有 `feedback.*` 凭据与行为向后兼容。

#### Scenario: 本地 Loopback PKCE / Device Flow 授权与撤销

- **WHEN** 用户在桌面端或 CLI 针对内置连接器（如 `github`）完成本地授权后查询状态并执行撤销
- **THEN** 令牌仅写入系统凭据管理器而无任何明文文件落盘；状态返回 `connected: true` 与脱敏来源信息（无令牌原文）；撤销后状态回到未连接且既有 `feedback` 凭据不受影响

### Requirement: 核心受控只读代理调用与零明文令牌暴露

核心 SHALL 提供 `connector.call`（及默认关闭的 opt-in 群工具 `connector_call`），首版内置 `github` 连接器仅允许调用静态声明的 `allowedHosts` 与只读 `GET` 路径白名单（不含写操作），由核心在内存中注入认证头并禁用跨站重定向跟跳（`redirect::Policy::none()`）；响应与错误消息 MUST 擦除任何潜在令牌字面值，模型、聊天历史与工具记录全程不得接触明文令牌；测试/验收端点覆写环境变量 MUST 仅接受 loopback 地址；配对移动端调用任何 `connector.*` RPC MUST 返回 `-32601`。

#### Scenario: 拦截越界主机与零明文泄漏

- **WHEN** 调用方尝试通过 `connector.call` 访问连接器白名单外的域名/路径或非只读方法，或在授权后执行白名单只读查询
- **THEN** 越界请求被本地拒绝且零网络发出；合法白名单只读查询由核心代发返回业务数据，历史记录与响应中不包含任何明文 token
