## ADDED Requirements

### Requirement: `participant receipt` 在严格绑定当前参与身份前提下支持按 `requestId` 查询

应用外参与者通道的 `participant receipt` SHALL 支持按 `clientRequestId` 或服务端 `requestId` 查询回执（至少提供其一；同时提供两者时必须指向同一条回执），并且 MUST 始终限定在当前未撤销的 `participantId` 范围内，撤销并重新授权后生成的新 `participantId` 仍不得凭旧 `clientRequestId` 或旧 `requestId` 读取历史回执。

#### Scenario: 同一参与者可凭服务端 `requestId` 查询委托回执

- **WHEN** 已获授权的应用外参与者使用当前 `callerId` 对同一群调用 `participant receipt`，仅传入先前委托返回的服务端 `requestId`
- **THEN** 核心 SHALL 返回对应的完整委托回执（与按 `clientRequestId` 查询一致，且在持有 `can_read` 时附带 `delivery`）

#### Scenario: 跨参与者或撤销重授后凭旧 `requestId` 查询被拒绝

- **WHEN** 其他调用者或被撤销后重新授权的新 `participantId` 传入旧委托的 `requestId` 调用 `participant receipt`
- **THEN** 核心 SHALL 拒绝请求并返回回执不可用错误，不泄露旧回执或投递信息
