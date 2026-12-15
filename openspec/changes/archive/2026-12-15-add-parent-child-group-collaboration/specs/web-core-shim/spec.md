## ADDED Requirements

### Requirement: 群关系和跨群事件可追溯

Rust RPC 注册表、Web 协议和 CLI SHALL 同步提供 `group.child.create`、`group.parent.set`、`group.participant.grant`、`group.participant.revoke`、`group.owner.transfer`、`group.delegation.get`。列表和变更事件 SHALL 区分父群、内部成员、外部参与及群主类型。只有真实执行中的模型工具能以该实例身份收发。

#### Scenario: 伪造执行或使用旧接口
- **WHEN** 客户端在普通 group.send、group.update 或管理请求中声称以另一来源实例行动，或把外群成员 ID 当成本群参与 ID
- **THEN** 拒绝伪造参数，不记录假作者或授予权限。未提供新参数的普通建群和单人群发送保持原契约

#### Scenario: 消息刷新和故障核对
- **WHEN** 目标群提交回复，来源端刷新、重连或读取请求进度
- **THEN** 按授权返回请求标识和真实状态，不向来源广播目标正文。诊断可关联来源执行、目标链、许可判断及失败位置。旧客户端不得误把外部群主当作待修复群主
