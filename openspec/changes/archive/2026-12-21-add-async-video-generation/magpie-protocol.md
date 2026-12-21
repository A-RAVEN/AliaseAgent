# 视频生成对接依据

2026-12-21 查阅 [Magpie 公开接口参考](https://github.com/yetone/magpie/blob/main/docs/reference.md#L641-L652)。以下是可离线查阅的协议边界，实际版本和可用目标需从当前连接发现。不得为探测提交生成。

- 网关通过 Streamable HTTP 暴露 MCP 路径 `/mcp/magpie/image`。视频提交工具为 `generate_video`，结果查询工具为 `generation_result`。按当前授权连接获取工具清单和输入结构，只有验证必需参数与结果关联方式后才可开放对应入口。
- 提交时可选 `model`。仅将工具声明允许的完整 `provider/model` 当作可指定目标。省略时使用网关设置，不能把它显示成特定模型。明确选择不可用时告知原因，禁止静默改路由。
- 视频内容路径为 `/v1/videos/<id>/content`。只能取回同一服务上已确认关联的结果，使用宿主管理的授权，禁止将密钥转发到外部地址。远端确认、本地验证和群内公开分别核对。

## 可核验的协议细节

2026-12-21 对照 Magpie 固定提交 [d1e6d54 的 MCP 服务实现](https://github.com/yetone/magpie/blob/d1e6d54cdf5ed278875222051e61737d4b408186/internal/gateway/image_mcp.go#L52-L170)、[提交和查询](https://github.com/yetone/magpie/blob/d1e6d54cdf5ed278875222051e61737d4b408186/internal/gateway/image_mcp.go#L474-L638) 与[模型参数](https://github.com/yetone/magpie/blob/d1e6d54cdf5ed278875222051e61737d4b408186/internal/gateway/image_mcp_models.go#L159-L183)。运行时仍须核对实际服务的 tools/list，不能从文案推断能力。

- 使用已配置网关的同源 /mcp/magpie/image。generate_video 的 arguments 含 prompt，可选 model 传完整目标。首帧参数为 image，服务支持且授权有效时用 data:image/...;base64,...。不得提交用户文件路径或任意外部 URL。
- model.enum 只在目标少时列出。核实可指定的完整 provider/model，避免截去前缀、丢失来源或根据说明文字猜测。未设置视频服务也可能出现工具或可选 model 字段。默认路线需单独的可用依据。不能确认时提示用户，不试发。
- 从 tools/call 响应 result._meta 读取。键 usemagpie.ai/pending 的值为 video_ 开头的任务 ID，后续 generation_result 的 arguments 只传 id。同一 ID 可继续等待。立即完成和查询完成均从 usemagpie.ai/files 数组中取一条 url，验证同源 /v1/videos/<id>/content 且与已知任务一致。只用同一来源授权取回，禁止重定向泄露和任意地址。不得依赖正文或输出签名链接。
- 两个键矛盾、缺少关联、isError 或失联不能自动重发。区分明确失败与提交结果未知，查询失败保留已有 ID。此版本没有视频取消工具，说明远端可能继续执行及计费。只在有可查证取消能力时提交取消请求。
- 群内根据这份材料与本仓库代码开发，无需访问外网。受控协议覆盖实际适配器入口，不能替代上游生成。本次不提交真实视频生成，不操作账号，不将“未确认配置”判作可用。
