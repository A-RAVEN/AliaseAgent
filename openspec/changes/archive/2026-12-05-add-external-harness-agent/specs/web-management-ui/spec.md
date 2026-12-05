## ADDED Requirements

### Requirement: Codex 型 Provider 的管理与探测

web Providers 页 SHALL 支持添加/编辑 **Codex 型 provider**：表单提供类型选择（`HTTP` / `Codex`）；选 Codex 时隐藏网关地址与密钥控件（不写 `base_url` / `api_key`），显示可选的 `command`、`startup_timeout_ms`、`shutdown_timeout_ms`（后两者留空 = 用缺省）；保存走既有 `config.save`，payload 带 `kind: "codex"`。HTTP provider 的现有表单、字段、探测与保存行为 MUST 逐字不变。本条覆盖既有 Provider 管理页对「每个 Provider 显示网关地址/密钥」的适用范围：Codex provider 不显示这两个字段，改显示 `command` / 超时。

Codex provider 的「探测」SHALL 走 `provider-model-discovery` 的 Codex 模型发现（`model/list` RPC，失败回退 `~/.codex/models_cache.json`）：成功时把模型目录写回该 provider 并显示模型条数/档位；失败时行内显示可归因原因（不静默清空旧目录），且不阻塞模板保存/聊天发送。探测器/缓存都失败时，模板编辑器按「模板编辑器的 provider 驱动模型与档位」的降级分支处理。

#### Scenario: 新建 Codex provider

- **WHEN** 用户在 Providers 页新建一个类型为 Codex 的 provider，填名称与可选 command 后保存
- **THEN** 配置的 `providers.<名>` 带 `kind: "codex"`、不含 `api_key`/`base_url`；重开编辑页仍显示 Codex 类型与 command

#### Scenario: Codex provider 探测成功

- **WHEN** 用户对一个可用的 Codex provider 点「探测」，`model/list` 返回模型
- **THEN** 该 provider 的 `models` / `discovered_at` 写回，行内显示模型条数与档位；HTTP provider 的探测路径不变

#### Scenario: Codex provider 探测失败

- **WHEN** `model/list` 失败且 `~/.codex/models_cache.json` 也不可用
- **THEN** 行内显示可归因失败原因，旧目录原样保留；MUST NOT 静默清空目录、MUST NOT 让 Providers 页崩溃

#### Scenario: HTTP provider 表单不变

- **WHEN** 用户编辑一个没有 `kind` 的既有 provider
- **THEN** 表单仍显示网关地址/密钥，探测仍走既有 `GET /v1/models`，行为与本能力引入前一致

### Requirement: 模板编辑器的 provider 驱动模型与档位

web 模板页 SHALL 保留既有 provider 下拉（列出全部 provider，含 Codex 型）；选中 Codex provider 时：模型改为下拉，数据来自该 provider 的 `models`（为空时先触发一次 `provider.probe`，显示 loading/失败态）；思考强度改为下拉，选项来自所选模型的 `supportedReasoningEfforts`，缺省预选 `defaultReasoningEffort`；**工具子集勾选保留**（与内置同语义，决定 MCP 桥上暴露哪些应用工具——2026-12-05 用户裁定）；隐藏 `input_modalities`、上下文窗口、压缩阈值与等待阈值控件（这些对 Codex provider 不适用）；保留系统提示词（人格）与头像控件。选中 HTTP provider 时，既有字段、目录回填、校验与保存行为 MUST 逐字不变。

`template.save` MUST NOT 再带模板级 `kind` 字段；模板的 `provider` 仍必填（Codex provider 也必须由模板显式引用）。探测与缓存都失败时，编辑器 SHALL 退回模型**自由文本**并显示可见提示（MUST NOT 静默给空下拉或偷偷写一个模型）；保存成功后重开编辑器仍能显示所选 provider/模型/档位。MUST NOT 再存在「种类」下拉。

#### Scenario: 选中 Codex provider 显示模型/档位下拉

- **WHEN** 用户在模板编辑器选中一个已有 `models` 的 Codex provider
- **THEN** 模型下拉列出该 provider 的模型；选中一个模型后 effort 下拉列出其档位并预选 `defaultReasoningEffort`；工具子集勾选照常显示，模态/窗口/压缩控件隐藏

#### Scenario: 目录为空时先探测

- **WHEN** 用户选中一个 `models` 为空的 Codex provider
- **THEN** 编辑器先触发一次 `provider.probe`（有 loading 态）；成功则填充模型下拉，失败则模型自由文本 + 可见提示

#### Scenario: 探测与缓存都失败的自由文本降级

- **WHEN** Codex provider 的模型发现两路都失败，且没有旧目录
- **THEN** 模型输入变成自由文本并显示「无法获取 Codex 模型目录」的可读提示；保存仍可用（当用户填了模型），MUST NOT 静默保存一个空模型

#### Scenario: 模板保存不带 kind

- **WHEN** 用户保存任意模板
- **THEN** `template.save` 的 payload 不含模板级 `kind`；仍带 `provider`；Codex provider 下不因缺 `api_key`/`base_url` 被拒

#### Scenario: HTTP provider 编辑器不变

- **WHEN** 用户在模板编辑器选中一个 HTTP provider
- **THEN** 字段、目录回填、校验与保存 payload 与本能力引入前一致；没有「种类」下拉
