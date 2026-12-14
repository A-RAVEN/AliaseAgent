## MODIFIED Requirements

### Requirement: 模板字段在保存前校验

保存模板时，系统 SHALL 校验模板名非空且添加时不重复、`provider` 非空且解析到已登记目标或内置本地目标。已登记目标要求模型非空，内置本地 Codex 与 Antigravity 允许省略模型并跟随 CLI 默认值。按提供方类型校验模型和工具，保留合法兼容字段。

#### Scenario: 校验网关模板
- **WHEN** 选择 HTTP 目标
- **THEN** **HTTP provider**（`kind` 缺席/空）：沿用既有校验——provider 已定义、工具名已注册、上下文窗口（若填写）为正整数、推理强度属于既有白名单 `AgentConfigResolver.kThinkingEfforts`。

#### Scenario: 校验外部模板
- **WHEN** 选择任意外部目标
- **THEN** **外部 provider**（Codex、Antigravity，含内置本地目标）：`tools` 与内置**同语义**（经 MCP 桥暴露给外部进程——2026-12-05 用户裁定），SHALL 照常做 `ToolCatalog` 工具名校验；跳过上下文窗口/压缩参数校验、`thinking_effort` 不再套本产品的五档白名单（允许空串或该目标模型支持的档位字符串）；`input_modalities` / `max_context_tokens` / 压缩参数若存在 SHALL 原样保留并在实例创建时打一行日志点名「对相应外部 provider 不适用」，MUST NOT 因此拒绝保存。

#### Scenario: 字段和头像的完整性
- **WHEN** 保存任一提供方的模板，包含头像或模态相关参数
- **THEN** `input_modalities` 的校验仍按既有规范只放行 `text`/`image`（目录里的 `video` 等取值 MUST NOT 因回填进入模板字段）；对两种外部 provider 该字段不参与执行但仍按同一规则持久化。**头像 `avatarPath` 的校验**（各类 provider 相同）：省略或 `null` 合法（= 不改）、`''` 合法（= 清除）、其它非字符串类型拒绝；非空时 SHALL 是一个落在产品附件目录（`attachmentsDir`）内、且**确实是文件**的路径——判定 SHALL 复用 `attachment.read` 的同一套写法（`p.normalize(p.absolute(...))` 后比较是否在目录内，即 `p.isWithin` 语义；**MUST NOT 用字符串前缀比较**，否则 `…\att` 会误容 `…\attacker`），并用「是文件而不是目录」的判定挡住把目录当头像；越出附件目录、文件不存在、或指向目录，SHALL 被拒绝并指出是头像字段与出问题的路径，MUST NOT 静默清空既有头像、也 MUST NOT 把任意路径写进配置。校验失败 SHALL 指出具体字段并保留用户输入，不得写入无效配置或清空其它配置段。

#### Scenario: 空模板名或空模型

- **WHEN** 用户把模板名留空，或将要求模型的已登记目标的模型留空并尝试保存
- **THEN** 保存被拒绝并指出具体空字段，不创建或修改任何配置

#### Scenario: 未知工具名（HTTP provider）

- **WHEN** 一个引用 HTTP provider 的模板含 `ToolCatalog` 中不存在的工具名
- **THEN** 保存被拒绝并列出未知工具，不得静默删除后继续

#### Scenario: 重复模板名

- **WHEN** 用户添加一个与既有模板同名的模板
- **THEN** 保存被拒绝并指出模板名重复，既有同名模板不变

#### Scenario: 未定义 provider（所有模板）

- **WHEN** 一个待保存模板引用了 `providers` 中不存在的 provider
- **THEN** 保存被拒绝并指出 provider 未定义，不创建该模板；模板 MUST NOT 因 provider 是 Codex 型而被放行

#### Scenario: 模板引用 Codex provider 仍必须有 provider

- **WHEN** 用户保存一个 `model` 非空、`provider` 为空或未提供的模板
- **THEN** 保存被拒绝并指出 provider 必填；MUST NOT 因为存在 Codex provider 就允许模板省略 provider

#### Scenario: Codex provider 下工具清单照常校验

- **WHEN** 一个引用 Codex provider 的模板 `tools` 含一个不在 `ToolCatalog` 的名字
- **THEN** 保存被拒绝并列出未知工具（与内置同语义——勾选的工具会真实经桥暴露，未知名字 MUST NOT 静默放行）

#### Scenario: Codex provider 下 effort 不按五档白名单拒绝

- **WHEN** 一个引用 Codex provider 的模板写了一个不在本产品五档白名单里的 `thinking_effort`（例如 Codex 模型支持的其它档位）
- **THEN** 保存不被本产品五档白名单拒绝；该值原样保留，运行时按 Codex 模型规范校验/投递

#### Scenario: Codex provider 下窗口/压缩键不参与校验

- **WHEN** 一个引用 Codex provider 的模板带着 `max_context_tokens` 或压缩参数
- **THEN** 保存不按内置窗口/压缩规则拒绝；这些键原样保留，实例创建时日志点名它们不适用

#### Scenario: 非法上下文窗口（HTTP provider）

- **WHEN** 一个引用 HTTP provider 的模板被填了零、负数或非整数的上下文窗口
- **THEN** 保存被拒绝并指出必须填写正整数，用户此前输入的其它字段仍保留

#### Scenario: 目录模态含 video 时模板仍只收 text/image

- **WHEN** 用户从含 `modalities.input = [text,image,video]` 的目录条目回填后保存
- **THEN** 写回的 `input_modalities` 至多为 `text`/`image` 的子集，不含 `video`，日志有一行点名略去的取值

#### Scenario: 头像路径越出附件目录或文件不存在

- **WHEN** 保存请求带的 `avatarPath` 指向附件目录之外的路径，或指向附件目录内一个已被删除的文件
- **THEN** 保存被拒绝、错误文本点名头像字段与出问题的路径，配置不变，既有头像保持原值

#### Scenario: 头像路径指向目录

- **WHEN** 保存请求带的 `avatarPath` 指向附件目录内的一个子目录
- **THEN** 保存被拒绝并点名该路径不是文件，配置不变

#### Scenario: 头像参数类型错拒绝

- **WHEN** `template.save` 的 `avatarPath` 是数字、对象或数组
- **THEN** 返回 `-32602` 并点名 `avatarPath` 字段，模板与配置都不改动

#### Scenario: 省略或 null 不改既有头像

- **WHEN** 修改一个已有头像的模板，请求里省略 `avatarPath` 或显式传 `null`
- **THEN** 写回后该模板的 `avatar_path` 保持原值，MUST NOT 被清空

#### Scenario: 新增模板不继承既有头像

- **WHEN** 用户新增一个模板并保存，请求里省略 `avatarPath`
- **THEN** 新模板没有 `avatar_path`（即使 `general` 或别的模板有头像也不沿用），模板页预览是身份图案

#### Scenario: 本地与已登记模板
- **WHEN** 使用本地 Antigravity 建立默认模型模板，另用已登记 Antigravity 和手输模型建立模板
- **THEN** 二者均可保存和重开，前者不创建 Provider、不强填模型，后者保留模型 ID 和明确的原生档位，均不需要 HTTP 上下文参数

## ADDED Requirements

### Requirement: Antigravity 模板沿用外部工具选择和快照语义
本地及已登记 Antigravity SHALL 共用 Codex 的应用工具建议、显式选择、模板导出和实例覆盖语义。模板工具控制应用桥，原生能力由运行环境和群授权共同约束。启用生图时沿用全局或固定生图目标。

#### Scenario: 手选后切换、派生与重开
- **WHEN** 新建时从网关切到 Antigravity，随后手选文件工具或明确清空工具，再切换目标、保存并派生
- **THEN** 首次按目标给出建议，之后保持手选结果（含空集）、头像、角色指令、生图设置及未改的兼容字段，成员覆盖只能收窄应用工具

#### Scenario: 实例变更
- **WHEN** 只修改模板，之后重建使用该模板的成员
- **THEN** 在途轮沿用原快照，重建后新会话采用新指令和工具清单，旧进程不能替新实例提交结果
