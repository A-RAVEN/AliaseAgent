# local-oauth-connectors

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-6f465fdb15efb322.bb1cc8dba6512837 本地 Loopback PKCE / Device Flow 授权与撤销

**通用本地 OAuth 授权与系统凭据托管** · add-local-oauth-connector-foundation (ADDED)

- **WHEN** 用户在桌面端或 CLI 针对内置连接器（如 `github`）完成本地授权后查询状态并执行撤销
- **THEN** 令牌仅写入系统凭据管理器而无任何明文文件落盘；状态返回 `connected: true` 与脱敏来源信息（无令牌原文）；撤销后状态回到未连接且既有 `feedback` 凭据不受影响

### S-a27a510ca42e40a0.539b4e4829511ce0 拦截越界主机与零明文泄漏

**核心受控只读代理调用与零明文令牌暴露** · add-local-oauth-connector-foundation (ADDED)

- **WHEN** 调用方尝试通过 `connector.call` 访问连接器白名单外的域名/路径或非只读方法，或在授权后执行白名单只读查询
- **THEN** 越界请求被本地拒绝且零网络发出；合法白名单只读查询由核心代发返回业务数据，历史记录与响应中不包含任何明文 token
