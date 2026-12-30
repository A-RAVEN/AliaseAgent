# agent-template-management Specification

## Purpose

规定 Agent 模板菜单的行为：在会话侧栏展示模板列表，支持添加与修改模板的 provider、模型、推理强度、系统提示词、工具集合、上下文窗口与**头像（可选上传覆盖，缺省画身份图案）**，保存前校验字段并完整写回 `~/.aliasagent/config.json`。模板修改只对之后创建或恢复的 Agent 实例生效（头像除外：它不进模型请求，保存后界面重拉即更新，且新增模板不继承既有头像）；模板删除自 `web-management-ui` 起开放（带引用守卫：被既有会话 `agent_type` 引用或 `general` 不可删），修改模板名与实例字段覆盖入口仍不提供，避免既有会话的 `agent_type` 引用悬空与撞名覆盖。
## Requirements
### Requirement: 模板菜单支持列表、添加与修改

应用 SHALL 在会话侧栏提供 `Agents` 入口，展示模板名称、模型与推理强度，并支持添加新模板和修改既有模板。编辑字段 SHALL 包含 provider、模型、推理强度、系统提示词、工具集合、上下文窗口**与头像**；普通模板名创建后保持只读。被其他模板选作整理模板、尚未被会话或在册成员占用且名称不为 general 时，允许改为未占用的新名称并同步所有整理引用。provider 选项 SHALL 来自已配置供应商的**全部键名**，工具选项 SHALL 来自统一 `ToolCatalog`，界面 SHALL NOT 显示 provider 密钥。模型字段 SHALL 为可从所选 provider 目录中选择的输入：目录非空时下拉列出目录条目（显示 `display_name`，值为 `id`）并保留手输任意模型名的入口（目录可能陈旧或网关不支持探测）；目录为空或未探测时输入框照旧手填。用户从目录选定某模型后，系统 SHALL 以该目录条目回填三个输入框的默认值：`max_context_tokens` 取 `context_window`（目录标"窗口未知"则留空并显示"目录未提供窗口，请手填（压缩阈值依赖它）"）、`input_modalities` 取 `modalities.input` 与 `text`/`image` 的交集（交集为空回落 `text` 并打日志点名略去了什么，目录原值仍在）、`thinking_effort` 的选项来自目录 `supported_reasoning_levels[].effort` 与既有执行层合法集合（`low`/`medium`/`high`/`xhigh`/`max`）的交集，目录中的 `none` 档位 SHALL 映射为"留空"（既有语义：absent = 不思考），交集之外的目录档位名 MUST NOT 静默消失——编辑器 SHALL 显示一行"目录档位 X 暂不被执行层支持，未列入"；产品不内置自建词表（实测三家网关词表不同），目录标"无已知档位"时保留手填、保存校验仍按既有合法集合执行。回填只发生在编辑器动作时：目录后续刷新 MUST NOT 回改已保存模板的字段。

**模板头像（本变更新增）**：模板 SHALL 有一个可选头像——上传了就显示上传图，没上传就显示由实体 id 生成的身份图案（默认图案的生成规则见 `web-chat-screen` 与 `agent-group-chat` 的对应要求，本能力只规定"头像字段怎么存、怎么校验、怎么随模板保存"）。头像 SHALL 以配置键 `avatar_path` 存在 `agent_types.<模板名>` 下，值是一个图片文件的绝对路径；图片本身 SHALL 经既有 `attachment.upload` 上传（同一套大小上限与文件头魔数判定），本能力 MUST NOT 另建上传通道或第二个头像目录。编辑器 SHALL 支持选择图片、预览当前头像、清除头像（清除 = 写回空值并回到身份图案）。头像字段在 `template.save` 参数里的语义 SHALL 是四态，MUST NOT 与"配置读取"混用：**省略或显式 `null` = 不改**（既有模板沿用原值）；**`''` = 清除**；**非空字符串 = 设为该路径**；**其它类型（数字/对象/数组）= `-32602` 拒绝**（写明字段名）。**新增模板**时省略头像 SHALL 得到"没有头像"，MUST NOT 沿用 `general` 或任何既有模板的头像——`AgentTemplateController` 的"新模板从 base 继承缺省字段"路径必须把头像排除在外。旧模板没有这个键 SHALL 正常加载并按身份图案显示，MUST NOT 让模板加载失败。头像缺失或文件已被移走时界面 SHALL 回落身份图案，MUST NOT 阻断模板列表、成员卡片或消息渲染。

**模板删除（web-management-ui 开放）**：应用 SHALL 提供删除模板入口（web 模板页 + `template.delete` RPC，新增 `AgentTypeRegistry.remove`）。删除 SHALL 带引用守卫：**被既有会话 `agent_type` 引用的模板 SHALL 拒删**并显示引用会话名单（防悬空引用）；**`general` 模板 MUST NOT 可删**（可归因拒绝，SessionRepository.create 默认 general）；删除 SHALL 写回 config 并触发组合根配置同步。整理模板的删除还须核对所有使用方。Provider 的删除与改名见 provider-model-discovery。

#### Scenario: 打开模板列表

- **WHEN** 用户点击会话侧栏的 `Agents`
- **THEN** 界面列出每个模板的名称、模型与推理强度，并提供添加和修改入口

#### Scenario: 添加模板

- **WHEN** 用户填写合法的新模板字段并保存
- **THEN** 新模板出现在列表和模板注册表中，可用于之后创建或恢复的 Agent

#### Scenario: 修改模板

- **WHEN** 用户修改一个既有模板的模型、推理强度、系统提示词、工具或上下文窗口并保存
- **THEN** 列表显示修改后的值，配置文件同步更新，且未开放编辑的既有字段保持不变

#### Scenario: provider 下拉来自全部已配置供应商

- **WHEN** 配置里存在两个 Provider，用户打开模板编辑器
- **THEN** provider 下拉同时列出两个名字，选中其一后模型下拉切换到该 Provider 的目录

#### Scenario: 从目录选模型触发回填

- **WHEN** 用户在非空目录中选定 `deepseek/deepseek-flash`（目录窗口 1048576、输入模态 text+image）
- **THEN** 上下文窗口输入框预填 1048576、模态勾选 text 与 image、推理强度下拉选项变为该条目 `supported_reasoning_levels` 的档位；用户改动后保存以用户输入为准

#### Scenario: 目录陈旧不影响手输

- **WHEN** 网关已下架某模型而本地目录未刷新，用户手输该模型名并保存
- **THEN** 保存成功（模型字段不因"不在目录内"被拒绝），界面可显示"不在最近一次目录中"的中性提示但 MUST NOT 阻断

#### Scenario: 模板头像上传后写回并可再读出

- **WHEN** 用户在模板编辑器为模板「甲」选择一张图片并保存
- **THEN** 保存走 `attachment.upload` 拿到路径、`template.save` 的 payload 带该 `avatarPath`，重新打开编辑器时预览是这张图，`agent_types.甲.avatar_path` 出现在 `~/.aliasagent/config.json` 里

#### Scenario: 清除模板头像回到身份图案

- **WHEN** 用户清除一个已有头像的模板的头像并保存
- **THEN** 写回的配置里该模板不再带 `avatar_path`（或为空串被规范成缺键），该模板的成员与会话显示身份图案

#### Scenario: 没有头像字段的旧模板正常加载

- **WHEN** 读取一份由旧版本写出的、任何模板都没有 `avatar_path` 的配置
- **THEN** 全部模板正常加载，编辑器的头像预览是身份图案，界面上任何位置都不报错

#### Scenario: 删除被会话引用的模板拒绝

- **WHEN** 用户删除被既有会话 agent_type 引用的模板
- **THEN** 拒绝并显示引用会话名单，不产生悬空引用

#### Scenario: general 模板不可删

- **WHEN** 用户尝试删除 general 模板
- **THEN** 可归因拒绝，general 保留

#### Scenario: 删除无引用模板成功

- **WHEN** 用户删除一个未被任何会话引用、且非 general 的模板并确认
- **THEN** 模板从注册表与配置移除，组合根同步，此后该模板名不可用于新会话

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

### Requirement: 模板保存保持配置完整并明确生效时机

模板保存 SHALL 写回完整的 `~/.aliasagent/config.json` 并更新内存模板注册表，providers、search、spill 和模板中未开放编辑的当前受支持字段 SHALL 原样保留，包括图片输入模态、命令超时、不可压缩要求与压缩参数；已明确废弃的键仍按既有规则告警并忽略，不承诺写回任意无法建模的键。首启或补问配置 SHALL 合并到现有配置，不得用全新缺省配置覆盖这些段。**生效时机分两类**：推理强度（`thinking_effort`）的修改 SHALL 对已在运行的 Agent 从**下一消息**生效（每轮装配时按最新模板与目录重新解析思考模式）；其余字段（上下文窗口、工具清单、模型、系统提示词等）修改 SHALL 只作用于之后创建或恢复的 Agent，已运行实例继续使用创建时的生效配置。界面与文档 SHALL 明确这一生效时机。（`general.max_context_tokens` 缺失不再是补问触发条件——缺席是合法状态、窗口取目录值，见 `agent-config` 的「生效上下文窗口的解析顺序」。）

#### Scenario: 保存后其它配置不丢

- **WHEN** 原配置包含多个 provider、搜索配置、spill 配置和一个带图片输入模态、命令超时、不可压缩要求与压缩参数的模板，用户修改该模板并保存
- **THEN** 重新读取配置文件后，上述其它配置和模板内未编辑字段均保持原值，只有被编辑字段发生变化

#### Scenario: 首启补问不清空已有配置

- **WHEN** 已有配置包含自定义模板、多个 provider、search 与 spill，而缺密钥（或 Provider 配置不完整）触发补问
- **THEN** 补问保存只合并必要字段，所有既有模板、provider、search 与 spill 均可读回，不得整份覆盖为缺省配置

#### Scenario: 推理强度修改下一轮装配生效

- **WHEN** 一个 Agent 正在运行，用户修改并保存其来源模板的 `thinking_effort`（如从 low 改为 high）
- **THEN** 该 Agent 从**下一条消息起的装配**使用新思考模式；若保存发生在某轮工具循环进行中，该轮已发出的请求保持原参数、该轮后续模型请求仍用旧档；其余字段（窗口、工具、模型、系统提示词）的修改对该实例仍然不生效

#### Scenario: 非推理字段仍创建时生效

- **WHEN** 一个 Agent 正在运行，用户修改并保存其来源模板的窗口或工具清单
- **THEN** 当前 Agent 的请求参数不变，之后创建或恢复的 Agent 才读到修改后的模板

### Requirement: 旧默认工具清单迁移必须可见

首启默认工具清单 SHALL 覆盖当前基础工具。对旧版首启已经写出的 `read_file`、`list_dir` 两项默认清单，系统 SHALL 给出可见迁移提示并升级为当前基础工具；用户自定义的其它工具清单 SHALL 原样保留。未知工具名不得借迁移之名静默删除。

#### Scenario: 旧默认清单升级

- **WHEN** 读取到由旧版首启生成的两项默认工具清单
- **THEN** 用户能看到迁移提示，升级后的清单包含当前基础工具，而不是静默只剩文件读取与目录工具

#### Scenario: 自定义清单不迁移

- **WHEN** 一个模板具有用户自行收窄或扩展的工具清单
- **THEN** 该清单不因默认迁移被改写，未知名字仍按显式错误处理

### Requirement: 首启默认包含子 Agent 工具且既有模板选择不被覆盖

当前基础工具清单 SHALL 包含 `spawn_subagent`，新首启配置 SHALL 使用该当前清单；旧版两项首启默认清单仍 SHALL 按既有可见迁移规则升级到当前清单。其它既有模板 SHALL NOT 因本 change 被自动添加 `spawn_subagent`，包括工具清单恰好等于上一版完整基础工具默认形状的模板。

上一版十项默认形状与“用户从当前清单主动移除 `spawn_subagent`”在磁盘上相同，系统 SHALL NOT 仅凭该形状推断用户希望自动升级。用户 SHALL 能在模板编辑器中显式添加或移除该工具；保存并再次加载后 SHALL 保持用户选择，已运行实例继续遵循创建时快照。任何迁移 SHALL NOT 静默删除未知工具、修改 provider 或模型字段，也 SHALL NOT 在提示或日志中暴露 provider 密钥。

#### Scenario: 既有十项模板不自动添加

- **WHEN** 读取到工具清单恰好等于上一版完整基础工具默认形状的既有模板
- **THEN** 加载后清单保持不含 `spawn_subagent`，使用该模板的 Agent 请求也不含其定义，其它配置段不变

#### Scenario: 用户删除后再次加载仍保持删除

- **WHEN** 用户从包含当前基础工具的模板中显式移除 `spawn_subagent`，保存并重新加载配置
- **THEN** 清单仍不含该工具，不因它与上一版默认形状相同而被自动加回

#### Scenario: 用户显式添加后新实例生效

- **WHEN** 用户在模板编辑器中添加 `spawn_subagent` 并保存，随后创建新的 Agent
- **THEN** 完整配置写回后包含该工具，新实例的模型请求包含其定义，已运行实例不热更新

#### Scenario: 旧两项首启清单仍迁移

- **WHEN** 读取到仅含 `read_file` 与 `list_dir` 的旧首启默认清单
- **THEN** 既有可见迁移升级到包含 `spawn_subagent` 的当前基础清单，未知工具和自定义清单仍按原规则处理

### Requirement: 目录中不存在的模型名可见提示

模板编辑器的模型行 SHALL 把"已保存的模型名不在该 Provider 当前目录里"变成可见状态，且 SHALL NOT 自动改写用户配置（「目录刷新不回改已保存模板」的既有条文不变）。提示 SHALL 按**编辑器打开那一刻的目录快照**计算（产品没有实时通道：关闭编辑器 → 在 Providers 页手动刷新 → 重开编辑器时按新目录重算）。两种情形 SHALL 用可区分的文案与视觉权重：该 Provider 有 `discovered_at`（已探测）但目录不含该 id（警示，意为"当前目录没有这个模型，发送会失败"）；从未探测（中性信息色，意为"还没有目录可查，不等于不存在"）——判定 SHALL 以 `discovered_at` 为准，SHALL NOT 用"目录是否为空"代替。手动刷新目录后提示 SHALL 按最新目录即时更新（重开编辑器时）。

#### Scenario: 已探测且不含该模型
- **WHEN** 模板的 Provider 已探测成功，保存的模型名不在目录中（如目录更新后旧模型被下架）
- **THEN** 模型行出现警示文案点名该模型名，配置不被改写

#### Scenario: 尚未探测
- **WHEN** 该 Provider 从未探测过（无目录）
- **THEN** 模型行出现中性文案说明"目录未探测"，不声称模型不存在

#### Scenario: 刷新后提示随目录更新
- **WHEN** 警示出现之后用户手动刷新目录，且新目录包含了该模型
- **THEN** 警示消失，不留残留

### Requirement: Codex provider 模板的桌面端只读呈现

本版 旧桌面端的 `Agents` 模板编辑器 MUST NOT 提供 provider 类型选择，也 MUST NOT 为引用 Codex provider 的模板走 HTTP provider 的目录/密钥/工具校验。打开一个 `provider` 指向 `kind: "codex"` provider 的模板时，编辑器 SHALL 以只读方式展示其名称、provider 名、模型、系统提示词、思考强度与头像，显示一句「Codex provider 的模板请在 web 管理屏编辑」的可读提示，并禁用保存（MUST NOT 因 HTTP 目录为空或密钥缺失误报、MUST NOT 写配置）。引用 HTTP provider 的模板，编辑器行为 MUST 逐字不变。

#### Scenario: 桌面端打开 Codex provider 模板只读

- **WHEN** 用户在 旧桌面端打开一个 `provider` 指向 `kind: "codex"` provider 的模板
- **THEN** 编辑器只读展示字段并提示「Codex provider 的模板请在 web 管理屏编辑」，保存不可用；没有发起任何写请求，也没有按 HTTP 目录/密钥误报

#### Scenario: 桌面端 HTTP provider 模板不变

- **WHEN** 用户在 旧桌面端打开一个引用 HTTP provider 的既有模板
- **THEN** 字段、provider 下拉、校验与保存行为与本能力引入前一致

### Requirement: 外部 agent 可以独立搭建并试跑一个角色模板

管理接口 SHALL 提供模板搭建所需的现有模板、可选执行方式、工具清单与默认工具，支持从零创建带角色提示词和工具选择的持久模板。CLI 和 GUI SHALL 读取同一份模板；该模板可直接用于新单聊。

#### Scenario: 在没有群的环境创建审稿员

- **WHEN** 外部 agent 查询当前环境的选项，创建网关模板「审稿员」，保存多行中文职责说明、指定模型和读取文件所需的工具
- **THEN** 在 GUI 模板列表可打开该角色，提示词和工具选择与提交值一致；新建单聊使用该模板读一份样稿，能从运行记录验证实际读到的内容和工具归属

#### Scenario: 使用已有的本地 Codex 执行方式

- **WHEN** 当前环境已发现本地 Codex，外部 agent 选择它创建模板并留空模型
- **THEN** 保存与新单聊试跑沿用 GUI 的本地 Codex 语义，能回读配置的桥接工具，无需创建 Codex provider 或再次登录

### Requirement: 修改和派生模板保留角色的其余设置

管理接口 SHALL 支持只修改指定字段，以及从一个模板派生为独立的新模板。省略字段 SHALL 保留原值；显式空工具列表 SHALL 遵循模板已有的空列表语义。创建与修改 SHALL 沿用模板的名称、字段和工具校验。

#### Scenario: 只改提示词，再派生一个角色

- **WHEN** 用户要求先给审稿员补一条输出格式要求，再从它复制一个「技术审稿员」并调整副本的工具
- **THEN** 原角色保留头像、执行方式、模型、原工具和高级配置；副本继承更新后的提示词与其他未指定字段；后续编辑副本只影响副本

#### Scenario: 错误输入不破坏已有角色

- **WHEN** 调用方用已占用的名字创建副本，或向已有模板提交未知工具
- **THEN** 返回可定位的错误，已有模板及同环境的其他角色均可按原设置使用

### Requirement: 模板编辑器支持按职能选配应用工具

桌面开发版与日常版的 Web 模板编辑页 SHALL 在表单内展示核心返回的工具组、每项用途、每组已选数与可选总数，支持展开、收起、搜索、整组选取或移除及逐项微调。保存的 `tools` SHALL 为去重的具体工具名。搜索、折叠和目录刷新 SHALL 保留用户已选项。

#### Scenario: 配置需要读稿但无需写稿的角色

- **WHEN** 用户清空工具选择，勾选“查找与读取文件”，再取消其中的图片读取并保存
- **THEN** 该组显示部分选中，重开模板仅包含保存时选中的具体名字；“写入与编辑文件”仍未勾选，后来加入读取组的新工具也需显式勾选

#### Scenario: 搜索时批量调整命中的工具

- **WHEN** 用户已选择一组工具，再按名称或用途搜索并批量移除匹配项
- **THEN** 界面标明批量操作作用于匹配项，清空搜索后原组内未命中的选中工具仍在，计数与完整清单相符

#### Scenario: 已保存的网页工具在本次启动时缺失

- **WHEN** 打开已选 `web_fetch` 的模板，而当前核心未注册它
- **THEN** 用户能看到原名和不可用状态，可主动移除；继续保留它并尝试保存时得到具体工具校验错误，原保存值仍在

### Requirement: 新建模板按执行方式推荐应用工具并尊重手选清单

应用 SHALL 对新建网关模板使用当前基础建议，对本地 Codex 与已登记的 Codex 类型使用同一份去重叠建议。Codex 默认略去常规文件检索、文本读写及命令执行的应用工具，每个略去的工具仍可显式选中并按模板经桥提供。页面 SHALL 说明 Codex 原生能力由外部运行时提供，网关自动装配的能力也须如实说明。新建草稿进入手选状态后，以及编辑或复制已有模板时，系统 SHALL 保留明确选择，包含空列表。

#### Scenario: 新建草稿先换执行方式再微调

- **WHEN** 尚未动过工具的网关新建草稿切到本地 Codex
- **THEN** 已选项切为 Codex 建议，应用的常规文本读写与 `run_command` 保持可见且未勾选；用户手动勾回 `read_file` 后再次切换目标，整份手选清单得到保留

#### Scenario: 空清单或独立副本重新打开

- **WHEN** 用户显式清空所有应用工具并保存，随后重开模板、复制该模板或在编辑已有模板时切换执行方式
- **THEN** 清单保持为空；具有自定义勾选的模板执行同样操作时保留其工具名，不重新套用推荐

#### Scenario: Codex 在单聊和群聊使用同一模板

- **WHEN** Codex 模板仅勾选 `read_file`，该角色分别进入单聊和担任群主的群聊
- **THEN** 两处的应用业务工具桥均只提供所选工具；群主另按角色获得派工、交卷能力，单聊没有群角色工具；页面不把此配置描述成对 Codex 原生写文件能力的限制

### Requirement: 生图工具独立启用并可覆盖全局模型

模板编辑器 SHALL 通过既有工具选择机制为普通网关和 Codex 模板启用或关闭生图，并在启用时允许选择“跟随全局”或固定 Provider 的稳定身份与完整生图模型 ID。编辑、派生、导出及现有管理接口往返 SHALL 保留选择与其余字段，旧模板升级保持原工具授权。模板设置沿用创建或恢复实例时的快照；跟随全局的实例 SHALL 在每次调用开始时读取当前全局目标。

#### Scenario: 改全局默认模型

- **WHEN** A 跟随全局，B 固定在旧模型，用户更换默认后两者再次调用
- **THEN** A 使用新默认，B 仍使用固定模型；已经开始的请求继续使用原目标

#### Scenario: 派生模板并调整生图覆盖

- **WHEN** 用户派生已固定生图模型的模板，通过管理接口修改派生模板的生图覆盖，再从界面打开
- **THEN** 派生项显示新选择，原模板的对话模型、工具清单与生图设置均保留

#### Scenario: 未选工具和缺少默认

- **WHEN** 模板未启用生图，或启用后跟随尚未设置的全局默认
- **THEN** 前者无法调用该工具，后者可保存并在配置处看到缺少默认的提示；实际调用不发起网络请求并告知如何选择模型

#### Scenario: 长期运行实例跨 Provider 改名

- **WHEN** 已固定目标的实例运行期间该 Provider 改名，旧名指向新建的另一 Provider
- **THEN** 实例继续按稳定身份访问原 Provider，显示当前名称；已发出的请求仍使用提交时冻结的目标。旧配置在迁移时只绑定一次原 Provider 身份

### Requirement: 模板编辑器按场景选卡、组合片段并展示实际内容

桌面 Web 管理界面 SHALL 提供场景及素材维护入口，允许在模板新建、编辑与派生时选择一个场景、至多一张角色卡及若干有序片段，可查看正文、增删、重排与切换修订。预览 SHALL 保留原有系统提示词并展示各段来源、版本、顺序和组合文本。角色能力与模板工具不匹配时 SHALL 提示缺口，保持用户选定的工具。

#### Scenario: 为实现者配卡并派生验收员

- **WHEN** 用户为“实现者”选择开发角色卡，换序“先读工件”和“提交测试记录”，然后派生“验收员”并替换其角色卡
- **THEN** 保存重开后各自预览与选择一致，原模板不受派生修改影响。如果角色卡要求的工具未选，界面列出缺口且不会自动授权工具。

### Requirement: 单聊和群成员各自预览并使用组合

系统 SHALL 在创建单聊与配置尚未启动的群成员时提供模板组合的预览与局部调整，展示模板自由文本、选定角色卡、有序片段、会话共用说明、成员专属说明及实例追加说明。管理者 SHALL 能在实际目标会话和成员上填写说明，看到各段归属，区分组装正文和动态群身份。局部修改 SHALL 仅落到目标实例。无组合的模板与未采用组合的历史实例 SHALL 保持现有行为。

#### Scenario: 群主维护方案，执行者只收到自己的工作要求

- **WHEN** 用户任命群主，在同一开发群给群主配置“和用户修订方案”，给执行者配置“按群主公开分工执行”，并添加一条群共用的交付约定
- **THEN** 两位成员的预览均含交付约定，各自只含自己的补充。角色卡文字不会任命群主，模板原文也不因本次配置而改变。

#### Scenario: 原模板继续用于单聊

- **WHEN** 用户直接用没有组合的旧模板创建单聊，或恢复升级前的会话
- **THEN** 正常使用原提示词和已有实例追加说明，无需先创建场景或迁移角色卡。

### Requirement: Antigravity 模板沿用外部工具选择和快照语义
本地及已登记 Antigravity SHALL 共用 Codex 的应用工具建议、显式选择、模板导出和实例覆盖语义。模板工具控制应用桥，原生能力由运行环境和群授权共同约束。启用生图时沿用全局或固定生图目标。

#### Scenario: 手选后切换、派生与重开
- **WHEN** 新建时从网关切到 Antigravity，随后手选文件工具或明确清空工具，再切换目标、保存并派生
- **THEN** 首次按目标给出建议，之后保持手选结果（含空集）、头像、角色指令、生图设置及未改的兼容字段，成员覆盖只能收窄应用工具

#### Scenario: 实例变更
- **WHEN** 只修改模板，之后重建使用该模板的成员
- **THEN** 在途轮沿用原快照，重建后新会话采用新指令和工具清单，旧进程不能替新实例提交结果

### Requirement: 配置与核对分层压缩偏好

桌面、配对 Android 及管理 CLI SHALL 支持普通模板的整理模板引用、通用要求和两层补充的保存、清空、派生、预览与读回。变更在使用方新建或按现有规则恢复时生效。

#### Scenario: 预览和跨服务风险
- **WHEN** 用户选用其他 Provider 的整理模板
- **THEN** 保存前可核对目标服务、模型、层级提示、接收材料范围和生效时机，不泄露密钥或真实私有历史。CLI 能在写入前取得相同信息

#### Scenario: 依赖变更
- **WHEN** 所引用模板改名、删除、直接自引或改选外部原生目标
- **THEN** 改名更新引用，删除被引用模板须列出依赖并拒绝悬空写入。无效、自引及不支持的目标在保存前拒绝，保留原配置

#### Scenario: 历史与恢复
- **WHEN** 已有实例折叠过程中修改整理模板，随后新建或恢复实例
- **THEN** 在途请求使用原快照。新配置仅用于后续适用的新批次，旧节点可追溯原版本。无新增字段的模板保持此前行为

### Requirement: 跨群工具按模板意图继承

系统 SHALL 为支持跨群操作的新模板和沿用旧默认工具且没有跨群选择的既有模板默认提供建子群、跨群发送、读取与决定工具。界面、CLI 和运行器 MUST 使用同一份生效规则，区分默认、显式开关与不可用原因。工具存在不得代替工作许可、参与授权或群主身份。

#### Scenario: 旧默认模板无需重新保存
- **WHEN** 旧模板沿用基础工具，未做跨群选择，或仅额外调整过视频偏好
- **THEN** 适用的跨群工具在下次解析时可用，无需逐项启用，原模板和视频偏好未被读取操作改写

#### Scenario: 自定义工具范围仍然有效
- **WHEN** 模板明确关闭工具、只选部分跨群工具、配置显式空集或自定义白名单，或成员将工具限制到子集
- **THEN** 解析、无关字段保存和重开均不扩大显式范围，无法安全判定的受限清单保持原状，详情提供原因和恢复默认入口

#### Scenario: 两个入口保存同一偏好
- **WHEN** 用户或外部 Agent 通过编辑器或 CLI 关闭一项，再恢复默认
- **THEN** 另一入口读回对应来源和生效选择，未改项目不变，恢复默认后仍按成员限制与执行器能力过滤
- **AND** 无来源工作授权或无目标许可的操作在生效前被拒绝

### Requirement: 视频工具的缺省值与显式覆盖

核心 SHALL 按工具区分继承、显式开启和显式关闭。继承时，原生适配可用则默认启用 `read_video`，成员可接收图片或有可用且已授权的视觉委托则默认启用 `video_overview` 与 `read_video_frames`。新工具没有声明缺省策略时 MUST NOT 自动加入旧模板。工具选择不得绕过既有工作授权、文件权限、成员子集或模型通道限制。原生首投和原生回看工具分别判断。

#### Scenario: 已有 general 模板在升级后读图

- **WHEN** 无版本的旧 `general` 已有 `read_image` 和 text/image 输入，未记录视频工具，目录只声明 text/image，成员没有收窄工具
- **THEN** 正常创建或恢复成员后可见概览和精读，原生视频不可用。无需用户重存模板或重建群，原有非视频工具集合保持不变

#### Scenario: 旧名单已经表达限制

- **WHEN** 旧模板的可选工具为空集、已有逐项视频选择，或成员只允许某个工具子集
- **THEN** 空集仍为空，已有视频选择保留，成员子集之外的工具不暴露。无版本且无视频项的其他非空旧名单仅在允许 `read_image` 或已授权视觉委托时继承画面工具，原生回看按原生能力继承，禁止将所有新工具批量并入旧配置

#### Scenario: 保存、派生和恢复默认

- **WHEN** 用户通过 Web 或 CLI 关闭精读，更新提示词、派生模板或重新发现模型，再对原模板恢复精读的缺省值
- **THEN** 显式关闭在恢复默认前一直有效，恢复后按当前能力求值，派生模板保留自己的选择。`template.list` 可区分选择来源、生效状态和不可用原因。只读加载不改写配置

#### Scenario: 工具开关不授予其他权限

- **WHEN** 成员显式开启读取工具但缺少可用通道、工作授权、文件权限或用户未授权视觉委托
- **THEN** 不得绕过限制读取文件、发送画面或选择其他服务。运行中能力不因保存设置而静默改变，后续新实例和恢复的实例使用新的解析结果

### Requirement: 音频和音乐工具继承

能力提供者 MUST 分别声明每个工具缺省值。未显式限制的新旧非空模板 SHALL 默认继承可用的附件本地音频概览、分段读取、音乐概览、乐句分析、比较、音符与声部分析，不依赖读图权限、通用工具集合或特定品牌。原生回听仅在声明支持、当前通道兼容且满足外发策略时默认生效。生成、编辑、外发与本机读写 MUST 遵循各自授权。

#### Scenario: 已有模板与受限成员

- **WHEN** 未记录音频选择、显式关闭、工具空集或成员具有受限子集
- **THEN** 仅适用模板继承本地读取。空集、显式关闭和成员限制保留，新增未声明工具不自动启用。Web 与 CLI 可读来源、覆盖和恢复继承，无需改写旧记录

#### Scenario: 仅配置视频生成的制片员

- **WHEN** 旧模板只有生成视频和查询状态，没有音频偏好，当前模型不支持原生音频
- **THEN** 恢复原成员即可按群授权在本地分析可见视频的音轨，不需重建群。不得因此开启原声外发、读取任意路径、剪辑、导出、生成或跨群能力

#### Scenario: 保存后仍然能恢复继承

- **WHEN** 用户在 Web 或 CLI 显式关闭单项、保存其他字段、派生模板，再将原模板该项恢复默认
- **THEN** 明示选择按模板独立保留，未选择的项继续随模块和接收能力求值。显式空集、明确受限的白名单与成员子集不被扩张。能力来源和实际可用原因与运行时一致，既有视频原生与画面工具限制不变

### Requirement: Software-development role presets are discoverable in template listing
`template.list` SHALL return a read-only `rolePresets` array defining `dev-owner`, `dev-coder`, and `dev-reviewer` with recommended system-prompt scaffolding and role-scoped tool subsets (including companion command output tools `read_spill`, `job_output`, `job_list`, `job_kill` whenever `run_command` is included) compatible with both gateway and external harness providers, without mutating existing user templates.

#### Scenario: CLI caller inspects `rolePresets` to bootstrap a coding and review team
- **WHEN** a user or external CLI caller calls `template.list`
- **THEN** the response contains `rolePresets` with `dev-owner`, `dev-coder`, and `dev-reviewer`, where `dev-reviewer` includes read/search/test tools while omitting file-write tools (`write_file`, `edit_file`) and none of the presets hardcode a provider or overwrite saved templates

### Requirement: 整表工具选择与逐项覆盖保持一致

Web、CLI 与实际成员目录 MUST 区分工具省略、替换、清空及恢复继承，按同一规则解析新建、保存、补丁和派生。

#### Scenario: 仅选受管的音频工具

- **WHEN** 可用模块下，空工具模板用整表替换选中音频概览，或以相同意图新建和派生
- **THEN** 新选择在保存、重载及生效目录一致，派生不影响原模板。不能因普通工具为空把明确选择丢掉

#### Scenario: 限制和覆盖

- **WHEN** 用户清空工具、修改无关字段、同次指定逐项覆盖、恢复继承或成员受子集限制
- **THEN** 显式空集保持受限，无关修改保留旧选择，同次逐项声明优先。明确关闭、模块不可用、外发限制及成员子集不被绕过，实际来源可查

#### Scenario: 普通工具与受管选择分开提交

- **WHEN** 编辑只提交普通项与单独的逐项选择，或只更新无关字段
- **THEN** 保留未改的明确选择和普通非空模板的动态继承。包含受管名的整表替换按所有工具重算，同次逐项选择优先。无覆盖的显式空集不得继承额外权限

### Requirement: 模板与成员支持可选同伴协作备注（`peerNotes`）及只读草稿生成

系统 SHALL 为模板配置增加可选纯文本字段 `peer_notes`（API/CLI 字段名 `peerNotes`），用于描述该模板在多人群协作中的行为特点与配合建议。该字段在 `template.save`、`template.patch` 与 `template.derive` 中 SHALL 遵循四态语义：
- 省略或显式 `null`：修改既有模板（`template.save` 编辑或 `template.patch`）时保持原值；**新建模板或通过 `template.derive` 派生模板时默认留空，MUST NOT 继承 `general` 或源模板的 `peer_notes`**；
- 空字符串或纯空白：清除并移除 `peer_notes` 键；
- 非空字符串：去除首尾空白后校验 Unicode 字符数不超过 1000 且不含除换行符（`\n`）与制表符（`\t`）以外的控制字符，校验通过后存储；
- 非字符串类型（数字、布尔、数组、对象）：以 `-32602` 拒绝并点名 `peerNotes` 字段。

`config.json` 加载归一化 SHALL 对 `peer_notes` 执行等价的类型校验与空白归一化。`templates::caller_summary` 与 `templates::effective` MUST NOT 透出 `peer_notes`。

群成员覆盖层 SHALL 支持可选字段 `overrides.peerNotes`（遵循相同的字符数上限与控制字符校验）；传入空字符串或纯空白时清除覆盖（不保留空键）并回退模板 `peer_notes`，非空字符串在当前群内覆盖模板值。`template.list` 与 `config.get` SHALL 透出非空的 `peer_notes`，`template.list` 另透出 `fields.peerNotes` 说明。

系统 SHALL 提供只读方法 `template.peerNotes.draft`（同时纳入 `methods.json` 路由契约与移动端白名单），仅基于本地 SQLite 既有持久化记录（`group_members`、`group_task_evidence(kind='steps')`、`gateway_attempts` 与 `group_activities(control=0)` 中指定模板及可选 `groupId`/`memberId` 的近期有界样本）返回结构化统计与简短可编辑中文草稿。该方法 MUST 严格只读（提前返回，绝不写入 `config.json`、广播 `config.changed` 或写入数据库），无历史样本时 SHALL 返回空草稿与明确提示；正式备注 MUST 仅在用户确认后经正常保存入口写入，任何 Agent MUST NOT 静默自动写入或覆盖同伴协作备注。

#### Scenario: 新建与派生模板默认不继承 `peerNotes`，清空与越界被正确处理

- **WHEN** `general` 模板配置了非空 `peer_notes`，用户新建模板「甲」或从 `general` 派生模板「乙」且均省略 `peerNotes`；随后用户尝试向模板「甲」保存超过 1000 字符或非字符串类型的 `peerNotes`
- **THEN** 模板「甲」与「乙」创建后均不带 `peer_notes`；超长或非字符串请求被 `-32602` 拒绝并点名 `peerNotes` 且不改动配置；传入空串 `""` 时移除已有的 `peer_notes`

#### Scenario: 群成员 `overrides.peerNotes` 覆盖模板值且留空回退

- **WHEN** 模板配置了 `peer_notes = "模板备注"`，用户通过 `group.member.update` 为该群成员设置 `overrides.peerNotes = "群内覆盖备注"`，随后再以空串清空覆盖
- **THEN** 覆盖生效期间该成员在当前群的生效同伴备注为 `"群内覆盖备注"`；清空覆盖后 `overrides` 不残留空 `peerNotes` 键并回退为 `"模板备注"`，原模板配置不受影响

#### Scenario: `template.peerNotes.draft` 只读返回统计草稿且不落盘

- **WHEN** 用户对已有真实群协作历史的模板调用 `template.peerNotes.draft`，以及对零历史的新模板调用 `template.peerNotes.draft`
- **THEN** 前者基于真实落库记录返回非空统计（`sampleSteps > 0`、`stats`）与一段可编辑中文草稿，后者返回 `sampleSteps = 0`、`draft = ""` 与明确提示；两次调用前后 `config.json` 字节与数据库均无任何写入变更

