## Why

用户想让已有的单聊助手或群成员按提示生成图片。它们使用的对话模型、提供图片生成服务的网关和最终选用的生图模型可以各不相同。此前在本机 Magpie 验证了按类型查询图片模型和通过 HTTP 生成图片，两步可以独立接入 AliasAgent。

## What Changes

- 保存或手动探测 HTTP Provider 时，同时发现图片生成模型。在 Provider 页分别展示对话与生图目录的结果。
- 在全局工具设置中选择默认生图模型。配置 Agent 模板时，可启用 `generate_image` 并选择跟随全局或指定另一 Provider 下的模型。
- 普通网关 Agent 和本地 Codex 共用应用工具。一次调用按文本提示生成一张图片。群成员可在同一条公开发言中把多张生成图穿插在相应段落之间，也可直接附图，由应用按提交顺序显示在文末。
- 生图结果未知时，宿主阻止同一请求被自动补发；群聊私图通过当前视图的附件读取权限提供预览。
- 群成员通过公开发言收到稳定的附件引用，启用了 `read_image` 的成员可以在需要时查阅图片。
- 本期交付文生图。视频生成、图片编辑和模型专属高级参数留待后续设计。

## Capabilities

### New Capabilities

- `agent-image-generation` — 生图模型选择、工具执行、图片保存和单聊及群聊的交付方式。

### Modified Capabilities

- `provider-model-discovery` — 增加独立的生图目录探测与状态，支持多个 HTTP Provider。
- `agent-template-management` — 模板工具配置支持生图模型继承与覆盖，派生、管理接口及生效时机与既有模板行为一致。
- `agent-group-chat` — 群成员和群主可在既有公开发言中附上指定的生成图，成员过程图沿用私有可见范围。
- `external-harness-agent` — 扩展 Codex 工具桥的调用身份、结果未知处理及群聊附件交卷协议。

## Impact

涉及 Dart 核心的 Provider 配置与模型探测、应用工具执行器与外部 Agent 工具桥、附件存储及群聊公开发言协议，另涉及 Web 管理页、会话时间线和管理 CLI。生成请求复用 Provider 的地址及凭据；现有用户升级后无需重新配置对话模型或登录。
