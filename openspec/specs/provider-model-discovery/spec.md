# provider-model-discovery Specification

## Purpose

规定 Provider 多条目管理与模型目录探测：Provider 支持增删改与改名，改名在同一保存动作内级联改写引用它的模板。探测对 `GET {base_url}/v1/models` 按 magpie 事实标准逐字段解析并持久化到 `~/.aliasagent/config.json`，模板编辑器从目录回填上下文窗口、输入模态与推理强度。探测失败时保留旧目录，密钥不出现在界面与日志里。
## Requirements
### Requirement: Provider 管理页支持增删改与改名

应用 SHALL 在会话侧栏提供 `Providers` 入口，展示每个 Provider 的名称、网关地址与目录状态（目录条数与 `discovered_at` 时刻），支持添加、编辑（密钥、地址）与改名。界面 SHALL NOT 以明文显示密钥。Provider 改名 SHALL 在同一保存动作内把旧键改为新键，并同步改写所有引用旧名的模板 `provider` 字段、全局生图默认值及模板的生图覆盖引用，配置一次原子写回。删除 SHALL 仅在上述引用全部解除后允许；被引用时该行 SHALL 列明引用来源并拒绝删除。

#### Scenario: 添加第二个 Provider

- **WHEN** 用户在 Providers 页填写新名称、网关地址与密钥并保存
- **THEN** 配置 `providers` 出现第二个键，既有 Provider 与其它配置段原样保留，模板编辑器的 provider 下拉同时列出两条

#### Scenario: 改名级联引用模板

- **WHEN** 用户把被两个模板引用的 Provider 改名并保存
- **THEN** 配置中旧键消失、新键携带原值，且这两个模板的 `provider` 字段同时变为新名，重新加载后无悬空引用

#### Scenario: 被引用时删除被拒

- **WHEN** 用户尝试删除一个仍被某模板引用的 Provider
- **THEN** 删除被拒绝，该行显示引用它的模板名列表，配置不变

#### Scenario: 仅用于生图的 Provider 改名或删除

- **WHEN** 用户改名一个仅由全局生图设置和模板生图覆盖引用的 Provider
- **THEN** 两处引用同步更新，上游模型 ID 原样保留；删除该 Provider 时能看到两处占用

#### Scenario: 改名后旧名称被另一网关复用

- **WHEN** 活跃实例固定的 Provider A 改名为 B，随后另建一个名为 A 的 Provider
- **THEN** 该实例下次请求使用 B 所代表的原 Provider；重启恢复后仍如此。若原 Provider 已被合法删除，残存快照报告目标失效，不会将请求发给同名新网关

### Requirement: 网关地址存储前归一化

保存 Provider 时，系统 SHALL 对输入的网关地址做且仅做一种规范化：剥掉尾随的 `/`，再剥掉尾部路径段 `/v1`（循环至不再以 `/v1` 或 `/` 结尾），其余路径原样保留。归一化后的值是存储与拼接的唯一真相：对话请求拼 `{base_url}/v1/messages`（既有 C++ 规则），模型探测拼 `{base_url}/v1/models`，两条拼接 MUST 同源不重复。

#### Scenario: 用户粘贴带 /v1 的网址

- **WHEN** 用户输入 `http://127.0.0.1:3425/v1` 并保存
- **THEN** 存储值为 `http://127.0.0.1:3425`，对话与探测 URL 分别拼成 `/v1/messages` 与 `/v1/models`，不出现 `/v1/v1/`

#### Scenario: 带子路径的地址不受影响

- **WHEN** 用户输入 `https://api.deepseek.com/anthropic` 并保存
- **THEN** 存储值逐字保留（尾部不是 `/v1`），两条拼接仍与现状一致

### Requirement: 模型探测请求形态

系统 SHALL 通过 业务进程侧 HTTP 客户端对 Provider 发 `GET {归一化 base_url}/v1/models`，请求头携带 `x-api-key: {api_key}` 与 `anthropic-version: 2023-06-01`（与对话请求同源的鉴权头），连接与读超时对齐产品既有对外 HTTP 超时数值（出处：`sidecar/src/web_fetch.cpp` 的 `FETCH_CONNECT_TIMEOUT_SEC = 15L` 与 `FETCH_TIMEOUT_SEC = 15L`）。触发时机 SHALL 只有两个：用户在 Providers 页手动点"探测"，以及保存 Provider（新增/改名/改地址/改密钥）成功后自动执行一次。除此之外系统 MUST NOT 在任何时机（启动、定时、后台）自动发起探测。

#### Scenario: 手动探测成功

- **WHEN** 用户对一个可达的 magpie 标准网关点击"探测"
- **THEN** 界面显示本次结果的"新增 N，更新 M，移除 K，丢弃 X"计数，目录与 `discovered_at` 写入配置

#### Scenario: 保存 Provider 后自动探测一次

- **WHEN** 用户保存一个新 Provider 且其网关可达
- **THEN** 保存成功后自动完成一次探测，目录状态显示在列表行内

#### Scenario: 启动不产生网络请求

- **WHEN** 应用带着含两个 Provider 的既有配置冷启动
- **THEN** 启动过程不发生任何模型探测请求（既有对话恢复行为不受影响）

### Requirement: 目录解析按 magpie 事实标准逐字段回落

解析 `{data:[...]}` 响应时，每个模型条目 SHALL 记录 `id`、`display_name`、`context_window`、`max_output_tokens`、`modalities.input`、`modalities.output`、`supported_reasoning_levels[].effort`、`native_endpoints`、`pricing`；`native_endpoints` 与 `pricing` 缺失 SHALL 记为"未知"（该网关文档语义：未知整个省略），MUST NOT 补齐成空集合冒充已知。回落规则：单条缺 `id` 或 `id` 非字符串 → 丢弃该条并打一行日志点名原始 JSON，其余条目照常入库，被丢弃条数 SHALL 计入"丢弃 X"而 **不计入**"移除"；`context_window` 缺失或非正整数 → 该条记"窗口未知"；`supported_reasoning_levels` 为 `[]` → 合法语义"无已知档位"，不算解析失败；`modalities.input` 含不在模板旧字段中的取值（如 `video`）→ 目录 MUST 照录原值，任何过滤只发生在回填模板输入框之时（检测≠能力，略去必须可见）。宿主 SHALL 根据原始输入列表独立解析视频能力，有效列表包含 video 为已声明，非空有效列表不含 video 为未声明支持，缺失、空或格式错误为未知。不得依据输出模态、模型名或 native_endpoints 推断支持。响应顶层不是对象、`data` 缺失或非数组 → 判定"该端点不是 magpie 标准目录"，本次结果整体作废，旧目录保留；完整原始响应 SHALL 写入 `~/.aliasagent/logs/model_discovery_error_<UTC 时刻>.txt`，界面 SHALL 显示总字符数、按既有配置 `spill.preview_chars` 长度的预览、以及"已略去多少字符、完整内容见 <路径>"（截断可见且可恢复）。

#### Scenario: 实测网关目录落库

- **WHEN** 对本机 magpie 网关探测成功（2026-11-04 实测其目录含 10 条、3 个上游）
- **THEN** 每个条目的 `id`、`display_name`、`context_window`（如 `deepseek/deepseek-flash` 为 1048576）、`modalities.input`（含 `video` 的照录）、`supported_reasoning_levels` 全部写入 `providers.<名>.models`

#### Scenario: 坏条目不砸整份目录

- **WHEN** 响应 `data` 数组里有一条缺 `id`
- **THEN** 其余条目全部正常入库，日志有一行点名被丢弃条目的原始 JSON

#### Scenario: 非标准响应整体作废

- **WHEN** 端点返回顶层数组或非 JSON 文本
- **THEN** 判定不是 magpie 标准目录，旧目录与 `discovered_at` 不变，界面显示总字符数、按 `spill.preview_chars` 长度的预览、"已略去多少字符"与完整响应落盘文件的路径

#### Scenario: 截断后全文仍可取回

- **WHEN** 原始响应超过预览长度且用户在界面看到截断标记
- **THEN** 按界面给出的 `~/.aliasagent/logs/model_discovery_error_<UTC 时刻>.txt` 路径能读到与网关返回逐字节相同的完整响应

#### Scenario: 目录与模板能力分别处理

- **WHEN** 两家 Provider 有同名模型，一家声明 video，另一家没有输入信息
- **THEN** 只有前者提供原生视频候选，后者显示未知。回填与保存模板不向旧 input_modalities 写入 video，不抹掉目录的原始声明

### Requirement: 目录持久化与整配置写回

探测成功的目录 SHALL 写入 `~/.aliasagent/config.json` 的 `providers.<名>.models` 数组并同步更新 `discovered_at`（UTC ISO 8601）。再次探测 SHALL 以新目录整体替换该 Provider 的旧目录（模型已从网关消失即从目录消失，替换结果通过"移除 K"计数可见，不静默消失）；"移除 K" SHALL 只统计本次响应中**完整解析成功且**不再出现的 `id`，解析期丢弃的条目 MUST NOT 计入 K 而 SHALL 计入"丢弃 X"（否则解析失败会被显示成网关下架，两种原因相反）。写回 MUST 保留 `version`、其它 Provider、`agent_types`、`search`、`spill` 各段原样。旧配置缺 `models`/`discovered_at` SHALL 按空目录、从未探测读取，无迁移代码；序列化 SHALL 写回这两个键使其可发现。

#### Scenario: 模型从网关消失

- **WHEN** 网关目录里原有、本地目录里也有的某模型在本次探测不再返回
- **THEN** 新目录不含该模型，界面结果计数"移除 1"，已保存模板的字段不被回改

#### Scenario: 旧配置直接可读

- **WHEN** 加载一份没有任何 `models`/`discovered_at` 键的既有配置
- **THEN** 每个 Provider 解析为空目录 + 从未探测，列表显示"未探测"，全部既有功能不回归

### Requirement: 探测失败可见且不破坏旧目录

连接拒绝、超时、非 200 状态码（含 401/404）等失败 SHALL 在 Providers 界面对应行显示"探测失败：<具体原因>"（HTTP 失败必须带状态码），该 Provider 的既有目录与 `discovered_at` MUST 原样保留；保存 Provider 后的自动探测失败 SHALL NOT 回滚已保存的配置。密钥 MUST NOT 出现在错误展示或日志里。

#### Scenario: 网关未启动

- **WHEN** 用户对网关进程未启动的 Provider 点探测
- **THEN** 行内显示连接失败原因，旧目录仍可被模板编辑器用作下拉来源

#### Scenario: 密钥错误 401

- **WHEN** 网关对探测返回 401
- **THEN** 界面显示"探测失败：HTTP 401"，日志与界面均不含密钥明文

### Requirement: native_endpoints 与 pricing 仅展示不门禁

目录中的 `native_endpoints` 与 `pricing` SHALL 原样存储并在模板编辑器选中模型时作为参考信息展示；系统 MUST NOT 依据 `native_endpoints` 缺失或不含 `/v1/messages` 而阻止选择该模型或报错（magpie 官方文档语义：该字段只标"哪些协议路径原生直通"，全翻译模型与路由组整个省略该字段，Messages 请求仍可用）。

#### Scenario: 无 native_endpoints 的模型仍可选

- **WHEN** 用户选中一个目录条目不含 `native_endpoints` 的模型
- **THEN** 正常回填与保存，无警告弹窗；若同 Provider 的其它条目带该字段，其值仅显示为说明文字

### Requirement: Codex 型 Provider 的模型与档位发现

本条 SHALL 覆盖既有「Provider 管理页支持增删改与改名」「模型探测请求形态」「目录解析按 magpie 事实标准逐字段回落」「目录持久化与整配置写回」对 **Codex provider** 的适用范围：Codex provider 没有网关地址/密钥，管理页显示 `command` / 超时；探测走本条的 `model/list` / `models_cache.json`，而不是 `GET /v1/models`；目录仍写 `providers.<名>.models` / `discovered_at`。HTTP provider 的既有四条要求逐字不变。

`kind: "codex"` 的 provider SHALL 使用与 HTTP provider 不同的模型发现路径：**不得**向 `base_url` 发 `GET /v1/models`（Codex provider 没有 `base_url`）。发现 SHALL 按以下优先级进行：

1. **`model/list` RPC**：为该 provider 的 `command` 起一个**短生命周期** app-server 连接，完成 `initialize` / `initialized` 后调用 `model/list`——参数为 `ModelListParams` 的 `cursor` / `limit` / `modelProvider` / `includeHidden`，响应为 `ModelListResponse` 的 `data` / `nextCursor`；SHALL 按 `nextCursor` 取完（不设自造上限），随后关闭该短生命周期进程。每个 `Model` SHALL 映射到既有 `ModelCatalogEntry`：`id` → `id`、`displayName` → `display_name`、`inputModalities` → `modalities.input`、`supportedReasoningEfforts` → `supported_reasoning_levels[].effort`、`defaultReasoningEffort` → `default_reasoning_effort`（`ModelCatalogEntry` 的新增可选字段）。映射结果 SHALL 写回 `providers.<名>.models` 并更新 `providers.<名>.discovered_at`（UTC ISO 8601）。
2. **`<当前数据根>/codex/models_cache.json` 回退**：RPC 不可用（无网络、未登录、版本不支持、连接失败）时，SHALL 解析该文件：顶层 `{fetched_at, etag, client_version, identity, models}`，`models` 每项 `{slug, display_name, description, default_reasoning_level, supported_reasoning_levels:[{effort, description}...]}`；按 `slug` → `id`、`display_name` → `display_name`、`default_reasoning_level` → `default_reasoning_effort`、`supported_reasoning_levels[].effort` → `supported_reasoning_levels` 的同一形状映射，并写回同一对 provider 字段（`discovered_at` 用回退发生时刻或缓存 `fetched_at`，MUST 在状态里标明来源是缓存）。
3. **两者都失败**：SHALL 保留该 provider 的旧目录与 `discovered_at` 不变，返回可归因错误（点名 provider、RPC 失败原因、缓存路径/解析失败原因）；MUST NOT 静默清空目录、MUST NOT 编造模型。

模板编辑器 SHALL 从该 provider 的 `models` 取模型下拉；选中模型后的 effort 下拉 SHALL 取该条目的 `supportedReasoningEfforts`，缺省预选 `defaultReasoningEffort`；运行时该档位经 `turn/start.effort` 投递。本能力 MUST NOT 再用本产品的五档白名单过滤/映射 Codex 档位（`low`/`medium`/`high`/`xhigh`/`max` 只是可能出现的子集，`ultra` 等 Codex 档位照常显示与保存）。`provider.probe` 对 Codex provider SHALL 走本要求；`provider.probeFetch`（首启向导）仍只服务 HTTP provider。

#### Scenario: model/list 分页并写回目录

- **WHEN** 一个 Codex provider 的 app-server 第一页返回 2 个模型 + `nextCursor`，第二页返回 1 个模型且无 `nextCursor`
- **THEN** 该 provider 的 `models` 有 3 条映射后的条目（含 `display_name` / 输入模态 / 档位 / 默认档），`discovered_at` 更新；短生命周期进程在查询后关闭；MUST NOT 发 `GET /v1/models`

#### Scenario: models_cache 回退

- **WHEN** `model/list` 因无网络/未登录失败，但 `<当前数据根>/codex/models_cache.json` 存在且形状合法
- **THEN** 目录按缓存映射写回，状态/日志标明来源为缓存；模板编辑器能显示缓存里的模型与档位

#### Scenario: 两路都失败保留旧目录

- **WHEN** `model/list` 失败且 `models_cache.json` 不存在或无法解析
- **THEN** 旧 `models` / `discovered_at` 原样保留，返回可归因错误；MUST NOT 清空目录、MUST NOT 静默返回空下拉

#### Scenario: 档位按模型给出且不套五档白名单

- **WHEN** 选中一个 `supportedReasoningEfforts` 为 `low`/`medium`/`high`/`xhigh`/`max`/`ultra` 的 Codex 模型
- **THEN** effort 下拉列出该六档并预选 `defaultReasoningEffort`；`ultra` 不被本产品五档白名单过滤掉

#### Scenario: 模板编辑器消费目录

- **WHEN** 用户在模板编辑器选中一个已有目录的 Codex provider
- **THEN** 模型下拉来自该 provider 的 `models`；选中模型后 effort 下拉来自该条目的档位，缺省为 `defaultReasoningEffort`；运行时投递经 `turn/start.effort`

#### Scenario: HTTP provider 的探测路径不变

- **WHEN** 用户对一个 HTTP provider 点「探测」
- **THEN** 仍走既有 `GET {base_url}/v1/models` 与既有目录解析；本要求只覆盖 `kind: "codex"` 的 provider

### Requirement: 生图目录独立发现与报告

每次既有 HTTP Provider 保存后探测或手动探测，应用 SHALL 查询归一化地址的 `/v1/models?kind=image`，将已确认具有图片生成能力的模型按 Provider 和完整 ID 归入生图目录。应用 SHALL 独立展示生图和对话探测结果，不以生成请求、模型名称或图片输入能力验证生图。冷启动和本地 Codex 的 app-server 探测 MUST NOT 触发该 HTTP 查询。

同一 Provider 稳定身份、归一化地址和凭据修订共同界定证据作用域。应用 SHALL 仅在分类查询返回非空、各条目均有正向生图证据，且同次默认目录含至少一个被分类查询排除的非生图条目时，记住已验证的分类能力。可单独确认的条目即使不足以证明过滤生效，也可作为生图候选。失败只保留同一配置修订的旧缓存；变更地址或凭据 SHALL 作废原修订的可用目录及证据并丢弃迟到响应。

#### Scenario: 默认目录没有列出生图模型

- **WHEN** 默认目录只有对话模型，带参数目录返回含斜杠的 ID 且条目标注 `kind=image`
- **THEN** 生图选择器列出完整 ID，聊天选择器保持原有目录，全程不调用生成端点

#### Scenario: 网关忽略查询参数

- **WHEN** 带参数查询仅返回同一批聊天模型，其中一个支持图片输入，全部缺少图片生成标记
- **THEN** 界面报告无法确认图片生成能力，不把这些模型加入自动发现的生图候选

#### Scenario: 权威空结果与失败有不同含义

- **WHEN** 已确认支持分类查询的网关成功返回空图片列表
- **THEN** 显示已发现 0 个模型并更新该目录；超时、异常响应或无法确认分类时则显示对应状态，保留旧目录和上次成功时间

#### Scenario: 两个目录独立完成

- **WHEN** 一项目录刷新成功而另一项失败
- **THEN** 成功项及时更新，失败项保留上次可用结果；同一 Provider 的较晚探测不会被早先请求的迟到响应覆盖

#### Scenario: 首次探测为空

- **WHEN** 当前 Provider 地址与凭据尚无分类查询证据，第一次带参数的查询返回空数组
- **THEN** 显示“未能确认”，不记录成功的分类能力；用户仍可手填已知模型

#### Scenario: 更换地址或凭据后收到空结果及迟到响应

- **WHEN** 已验证的 Provider 更换归一化地址或凭据，新查询返回空数组，旧查询的成功响应随后到达
- **THEN** 新配置显示“未能确认”，不把旧目录用作当前候选，也不沿用旧的证据或成功时间。旧响应被丢弃；仅改显示名则保留同一配置的证据

#### Scenario: 查询参数被忽略但原始目录含生图条目

- **WHEN** 两个请求返回相同的混合列表，其中某条有明确图片生成标记
- **THEN** 可列出该模型，但不记录网关已支持分类查询；后续空响应仍不足以判定为 0

### Requirement: Antigravity 使用账号实际模型与思考档位
指定目标的探测 SHALL 读取官方 CLI 当前账号可用的模型、默认项和按模型联动的思考档位，保持原始 ID，选择后在新建与恢复时生效。不得发送模型消息、调用 HTTP 模型目录、借用 Codex 缓存或将对话模型当作生图网关。自动选择不得改变用户显式配置。

#### Scenario: 按当前模型更换档位
- **WHEN** 用户选择另一模型，CLI 更新其可选档位和默认值
- **THEN** 展示和实际执行使用新模型的有效值，没有档位时省略覆盖，不套用 HTTP 或 Codex 的枚举，显式选择无法生效时指出原值及原因

#### Scenario: 探测失败或返回顺序颠倒
- **WHEN** 两个目标先后探测，前者迟到，后者离线、未登录或目录为空
- **THEN** 结果按目标和当前请求归属更新，不覆盖其他目标、旧有效目录和用户输入。说明恢复办法，仍可手填已登记模型或使用本地默认值，允许保存和发起独立执行

#### Scenario: 本地与已登记的目录范围
- **WHEN** 本地探测成功，随后同名登记目标切换命令或类型
- **THEN** 本地探测不写用户 Provider，已登记目录仅随匹配的目标和来源保存，来源变化后不把旧目录当成新来源的探测结果

### Requirement: 独立解析音频输入声明

宿主 SHALL 从有效 modalities.input 独立解析 audio，区分支持、不支持和未知，结合通道、当前模型和预算判定实际能力。

#### Scenario: 仅有输出或视频声明

- **WHEN** 只有 audio 输出、只有视频输入、字段缺失或目录支持但路由不能传音频
- **THEN** 不得根据模型名、输出或视频推定可发送音频。保留原始声明和实际不可用原因，不影响其他模态
