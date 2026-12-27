# agent-config

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-70ececb3c78ffd14.d44fdcc3c47c9b0a Config file exists and valid

**Provider configuration file** · 主规格

- **WHEN** the app starts and `config.json` exists with valid structure
- **THEN** providers and agent types are loaded into the runtime registry

### S-cf710ade4bff69c0.24fa564f4a79f7ec Config file does not exist

**Provider configuration file** · 主规格

- **WHEN** the app starts and `config.json` does not exist
- **THEN** the app prompts the user to enter an API key via a setup dialog, then creates the config file

### S-1cab455963f67eb6.6002a77a44086f41 Config file malformed

**Provider configuration file** · 主规格

- **WHEN** the app starts and `config.json` contains invalid JSON
- **THEN** the app displays an error with the file path and problem description

### S-f078017994dcafa9.5742607b2bf98c78 按类型校验执行字段

**Provider definition** · 主规格

- **WHEN** 读取、保存或预检三类 Provider
- **THEN** HTTP provider SHALL 包含 `api_key`（必填）与 `base_url`（可选，默认该供应商的标准端点；存储值是 Providers 管理页归一化后的形式，既有规则不变）；Antigravity provider 的命令默认为 `agy`，超时、无网关字段和多条目的规则与 Codex 一致。Codex provider MUST NOT 要求 `api_key` / `base_url`，并 MAY 包含 `command`（字符串；显式配置优先，缺省/`codex` 走自动发现链）、`startup_timeout_ms`（整数，缺省 60000，范围 1000..600000）与 `shutdown_timeout_ms`（整数，缺省 5000，范围 100..60000）——后两者缺省/范围**复用** MCP 连接/关闭超时常量（`rust/core-host/src/native/store/config.rs` / `rust/core-host/src/native/mcp.rs`），不另编数字。配置结构 MUST NOT 拒绝多个 Codex provider 条目（map 天然容纳），语义、文档与测试按单个 Codex provider 走——多条目没有被设计的用途（账号隔离在成员的 `CODEX_HOME`，不在 provider）；每个条目的 `command` 各自解析；HTTP provider 上出现这三个外部执行专属键 SHALL 被忽略并打一行日志，MUST NOT 影响 HTTP 行为。`AppConfig.fromJson` MUST NOT 因未知 `kind` 抛错或阻止应用启动；拒绝发生在 provider 保存 / 配置校验 / 候选预检。

### S-d4b093b6f41457e7.5c3f488c2f7c0456 目录来源与配置往返

**Provider definition** · 主规格

- **WHEN** 加载或序列化带目录的 Provider
- **THEN** 每个 provider 条目 MAY 包含 `models`（模型目录条目数组）与 `discovered_at`（上次成功发现的 UTC ISO 8601 时间戳）；`models` / `discovered_at` 缺席时 SHALL 读作空目录、从未发现。HTTP provider 的目录来自既有 `GET /v1/models` 探测，Codex provider 的目录来自 `model/list` / `models_cache.json`（见 `provider-model-discovery` 的「Codex 型 Provider 的模型与档位发现」）；Antigravity 目录来自该目标的 ACP 账号会话，三种来源都遵守同一条目录回落规则：`models` 存在但不是数组 ⇒ 整体回落空目录并打一行点名原始值的日志；是数组时缺字符串 `id` 的条目逐条丢弃并各打一行日志。`toJson` SHALL 写回 `models` / `discovered_at`（有值时），HTTP provider 照旧写 `api_key` / `base_url`，两种外部 provider 写 `kind` / `command` / 两个超时并 MUST NOT 写 `api_key` / `base_url`。

### S-55d126fe9ce10af6.3f4ad27bb374be97 读取 HTTP provider 配置

**Provider definition** · 主规格

- **WHEN** 一个 Anthropic provider 配置了 `api_key` 与 `base_url`
- **THEN** 运行时仍按既有规则解析该 provider 的 API key 与端点，供引用它的模板使用

### S-c96e78889aa93a14.abce22c08db1d972 HTTP provider 缺 API key

**Provider definition** · 主规格

- **WHEN** 一个 HTTP provider（无 `kind`）没有 `api_key`
- **THEN** 系统 SHALL 在启动或候选预检时显示错误，点名该 provider 缺凭据

### S-6195aeca66ec8f8d.0c58108a24343e35 旧 HTTP provider 条目

**Provider definition** · 主规格

- **WHEN** 一个 provider 条目只有 `api_key` 与 `base_url`（旧版本写出）
- **THEN** 它以空目录、`discovered_at` 缺席加载，所有既有行为不变

### S-c6ac85b5ed74ffc4.ae762970d02bb719 坏目录条目逐条回落

**Provider definition** · 主规格

- **WHEN** 一个 provider 的 `models` 数组里有一个条目缺字符串 `id`
- **THEN** 该条目被丢弃并打一行点名原始值的日志，其余条目照常加载，序列化写回存活目录

### S-95af7136d0df24de.e5f80c93f57855e1 Codex provider 不需要 api_key/base_url

**Provider definition** · 主规格

- **WHEN** 配置里有一个 `{"kind":"codex","command":"C:\\...\\codex.exe","startup_timeout_ms":60000}` 的 provider，没有 `api_key` / `base_url`
- **THEN** 该 provider 正常加载；`config.get` 的脱敏视图带 `kind` / `command` / 超时，不带密钥；模板可以用它的名字作为 `provider`

### S-aec169f157f66b1b.f9cfffa98079c43d Codex provider 字段往返（多条目不被拒绝）

**Provider definition** · 主规格

- **WHEN** 配置里出现两个 Codex provider（各自不同的 `command`），保存并重新读取
- **THEN** 结构不拒绝、不合并：两个条目的 `kind` / `command` / 两个超时逐字保留；`toJson` 不写 `api_key` / `base_url`；两个条目各自解析自己的命令（语义按单个 Codex provider 走，见要求正文）

### S-b9262927234587c8.74464998129e07dc 未知 provider kind 被拒绝

**Provider definition** · 主规格

- **WHEN** 一个 provider 条目的 `kind` 是 `"gemini"`（本版未实现）
- **THEN** provider 保存 / 配置校验拒绝它，错误点名 `gemini` 并列出 `codex` 和 `antigravity`；MUST NOT 被当作 HTTP provider 使用

### S-03141c69e015fb34.7b74efff23542f9c HTTP provider 上的 Codex 专属键只忽略不生效

**Provider definition** · 主规格

- **WHEN** 一个没有 `kind` 的 provider 写了 `command` 或两个超时
- **THEN** 该 provider 仍按 HTTP 路径工作；日志有一行点名这些键被忽略（不静默吞掉）

### S-46190d0c060a4f28.007cd3bdb3682409 两种外部类型并存并改名

**Provider definition** · 主规格

- **WHEN** 用户保存 HTTP、Codex 和两个使用不同命令的 Antigravity 条目，再改名其中一个
- **THEN** 模板引用跟随改名，两个命令与超时独立往返，外部条目无网关密钥或地址，HTTP 凭据与 Codex 目录保持不变

### S-95eef765442a2306.cb2d1e81c7e2372b 内置名称已被历史配置占用

**Provider definition** · 主规格

- **WHEN** 老配置含名为 `@local/antigravity` 的用户条目
- **THEN** 旧模板继续引用原条目，内置目标不得覆盖它或产生同名歧义，用户仍可通过其他名称登记 Antigravity

### S-ffd83ed3316dbfbb.c96114a9c763cff3 Agent Type loaded

**Agent Type definition** · 主规格

- **WHEN** the "general" Agent Type is defined with provider "anthropic", model "claude-sonnet-4-6", system prompt, and tools ["read_file", "list_dir"]
- **THEN** the General Agent Type is available for use in conversations

### S-39cbac6cbefc31ea.0eb7777027e49e62 Agent Type references unknown provider

**Agent Type definition** · 主规格

- **WHEN** an Agent Type references a provider name not defined in `providers`
- **THEN** the system SHALL display a configuration error at startup

### S-4518a3f4ffe30dd1.56e3718eddaa912c Lookup existing type

**Agent Type registry** · 主规格

- **WHEN** the registry is queried for "general"
- **THEN** the corresponding AgentTypeConfig is returned

### S-69136a30e10a0d91.1a6760a0e2c24831 Lookup non-existent type

**Agent Type registry** · 主规格

- **WHEN** the registry is queried for a name not registered
- **THEN** null/None is returned

### S-64c4716bdbde8bee.0847762e75767535 Add and update a type

**Agent Type registry** · 主规格

- **WHEN** a new Agent Type is registered or an existing Agent Type is replaced through the template save path
- **THEN** lookup returns the new or updated definition and all other registered Agent Types remain available

### S-71bd66cb20c9578b.2d60c86c9390d965 Resolve by owning session

**Agent Type registry** · 主规格

- **WHEN** two sessions name different Agent Types and their Agents are created or restored
- **THEN** each Agent receives the template named by its own session rather than the `general` template

### S-16415b43ebb923d6.156ea068e3395d08 Missing session template

**Agent Type registry** · 主规格

- **WHEN** a session names an Agent Type that is not registered
- **THEN** Agent creation fails with an error naming that Agent Type and the system does not silently use `general`

### S-ba865a71724d87b3.7c9b39d63db82442 Adding a new provider

**Provider extensibility** · 主规格

- **WHEN** user adds an "openai" entry with api_key in the config file
- **THEN** the provider is available for Agent Types to reference (even if runtime adapter not yet implemented for API calls)

### S-eab0dd253875c2df.ea58ed025898701f Thinking enabled with explicit effort level

**Thinking effort in Agent Type config** · 主规格

- **WHEN** the "general" Agent Type is defined with `thinking_effort: "high"`
- **THEN** adaptive thinking is enabled with high effort, regardless of catalog defaults

### S-fc3bbfd8e63be8c9.bc655f7b7ea38952 Thinking derived when absent

**Thinking effort in Agent Type config** · 主规格

- **WHEN** an Agent Type does not include `thinking_effort` and its model's catalog entry lists reasoning efforts
- **THEN** the default effort is the middle entry of the catalog's non-`none` whitelist efforts ordered by `kThinkingEfforts` (e.g. flash's low/high/max → high; qwen's low/medium/xhigh → medium)

### S-e202dc20de088031.fafa1d16aca2380e Thinking disabled (catalog without reasoning)

**Thinking effort in Agent Type config** · 主规格

- **WHEN** an Agent Type does not include `thinking_effort` and its model's catalog entry has no reasoning efforts (or the provider was never probed)
- **THEN** extended thinking is disabled

### S-3aa2f3ace98be9c0.c0102c0f590da638 Thinking disabled (unrecognized value)

**Thinking effort in Agent Type config** · 主规格

- **WHEN** an Agent Type has `thinking_effort: "unknown"` or any non-whitelist value
- **THEN** extended thinking is disabled (same as absent-without-catalog)

### S-593accf8fd1a8564.cf1320ba0485281e Declared with image support

**Image input modality in Agent Type config** · 主规格

- **WHEN** an Agent Type is configured with `input_modalities: ["text","image"]`
- **THEN** the runtime config reports both modalities and image blocks are allowed into requests for that type

### S-7783aa83dc76b6c2.c0c1471d0fa3fe88 Absent means text only

**Image input modality in Agent Type config** · 主规格

- **WHEN** an Agent Type has no `input_modalities` key
- **THEN** the runtime config reports exactly `["text"]`, and no `image` block is ever put into a request for that type

### S-a7c6119b127571ba.202a2467ff307abe Illegal value falls back with one log line

**Image input modality in Agent Type config** · 主规格

- **WHEN** an Agent Type has `input_modalities: "image"` (a string, not an array) or `["text","audio"]`
- **THEN** the runtime config reports `["text"]`, and one line naming `input_modalities` with the raw value is printed

### S-eb881c2bb6e8b408.6b35151630a59d2b Written back on save

**Image input modality in Agent Type config** · 主规格

- **WHEN** an Agent Type is serialized with `toJson`
- **THEN** the output contains the `input_modalities` key with the resolved values

### S-7c837ce3ef9fd46c.b6404fb48fac4bdd 目录有正数窗口时以目录为准

**生效上下文窗口的解析顺序** · 主规格

- **WHEN** 模型在所属 Provider 当前目录里且 `context_window` 为正整数，无论配置是否带 `max_context_tokens`
- **THEN** 生效窗口等于目录值，覆盖值（若有）被忽略并打一行日志

### S-5310b5f0003e56b6.944f12cfe1cea2bd 目录缺失时用覆盖值

**生效上下文窗口的解析顺序** · 主规格

- **WHEN** 该 Provider 尚未探测、或目录里没有该模型、或目录窗口非正，且配置带正整数 `max_context_tokens`
- **THEN** 生效窗口等于覆盖值，创建正常

### S-5315aab2916ccdd2.1138634b596dfe6a 双缺显式失败

**生效上下文窗口的解析顺序** · 主规格

- **WHEN** 目录无可用值且配置没有合法覆盖（缺键、非正数）
- **THEN** 创建 Agent 失败，错误消息点名模板名并写明两条出路，不发生任何数字回落

### S-ac9574ab382c88c1.1105b5407f31798d 支持推理的模型取目录中间档

**缺省思考强度的推导** · 主规格

- **WHEN** 配置没有 `thinking_effort` 键，目录条目 `reasoningEfforts` 为 [low, high, max]（flash）
- **THEN** 生效强度为 high（三档中间档），思考模式 adaptive

### S-ab797358ed810385.19e4c84cafea72c1 声明 medium 的模型真的取 medium

**缺省思考强度的推导** · 主规格

- **WHEN** 目录条目 `reasoningEfforts` 为 [low, medium, xhigh]（qwen）
- **THEN** 缺省强度为 medium

### S-9fca54b33f7b2409.f90878a39b6604c7 无推理能力或目录缺失保持关闭

**缺省思考强度的推导** · 主规格

- **WHEN** 配置没有该键，且 `reasoningEfforts` 为空、全 `none`，或该 Provider 尚未探测
- **THEN** 生效思考模式为 disabled

### S-8e89889b289b0451.dc22c4cc63c7e464 显式档位永远优先

**缺省思考强度的推导** · 主规格

- **WHEN** 配置写着 `"thinking_effort": "xhigh"`，目录声明支持推理
- **THEN** 生效强度为 xhigh（显式优先于目录中间档）

### S-48d511a7560292c7.23c62a0ec2c933a0 读取带头像的模板

**Agent Type 头像字段（`avatar_path`）** · 主规格

- **WHEN** `agent_types.甲.avatar_path` 是附件目录内一个存在的图片路径
- **THEN** 运行时配置报告该模板有头像覆盖，界面的模板头像、该模板成员与会话头像都用这张图

### S-a1cd23c5b6cd268a.a22bced5d221b775 模板没有头像字段

**Agent Type 头像字段（`avatar_path`）** · 主规格

- **WHEN** `agent_types.甲` 没有 `avatar_path` 键
- **THEN** 运行时配置报告该模板没有头像覆盖，界面按实体 id 画身份图案，日志里没有因此产生的告警

### S-5a6a263cd0fb644a.c2c94cd5fb5d1bcc 非法头像值回落并留痕

**Agent Type 头像字段（`avatar_path`）** · 主规格

- **WHEN** `agent_types.甲.avatar_path` 是数字、对象、或空串
- **THEN** 运行时配置报告该模板没有头像覆盖，并有一行日志点名 `avatar_path` 与原始值

### S-b9a890d9c491ca6c.209dba8a8db1a086 写回只在有值时

**Agent Type 头像字段（`avatar_path`）** · 主规格

- **WHEN** 分别保存一个有头像与一个没有头像的模板
- **THEN** 有头像的写回带 `avatar_path`，没有头像的写回不带该键（不写空值、不写 `null`）

### S-8314693db4839c68.82fc4e904144509d 读取用户资料

**用户资料与头像（`profile` 块）** · 主规格

- **WHEN** 配置里 `profile` 为 `{"avatar_path": "<附件目录内一张图>", "user_id": "alice"}`
- **THEN** `config.get` 返回该头像路径、该用户标识与实际生效种子 `alice`，界面上用户消息旁显示这张图

### S-30145b19a25495d4.5d799d164ce2cbaf 没有 profile 块

**用户资料与头像（`profile` 块）** · 主规格

- **WHEN** 配置里没有 `profile` 键
- **THEN** 用户头像按常量种子画身份图案，`config.get` 返回空的头像路径、空的用户标识与 `identitySeed = "local-user"`，日志没有因此产生的告警

### S-4479a5ba2d2b6f48.bc8026b09bace4ef 非法 profile 或字段回落并留痕

**用户资料与头像（`profile` 块）** · 主规格

- **WHEN** `profile` 是字符串/数组，或 `profile.avatar_path` 是数字、`profile.user_id` 是空串
- **THEN** 相应值读作"没有该值"，有一行日志点名字段与原始值，其余字段照常解析；`identitySeed` 回落到常量缺省值

### S-6cc884c3c3e15689.3f19b1d6b8404cdd 保存时只写有值的块

**用户资料与头像（`profile` 块）** · 主规格

- **WHEN** 用户从未设置头像与标识，或清除了头像且没有手写 `user_id`
- **THEN** 写回的配置里没有 `profile` 块（不写空对象、不写空字符串键），也没有凭空写出的 `identitySeed` 键

### S-757d87a83fa965f6.8fac2a4ca6a6bd20 只提交 provider 的保存不抹掉用户资料

**用户资料与头像（`profile` 块）** · 主规格

- **WHEN** 配置里已有 `profile`，用户在 Provider 页保存一次（该保存只提交 provider 表）
- **THEN** 写回后 `profile` 仍在，头像路径与用户标识逐字不变

### S-ea560df51b6c3e31.e3949ac6f30acdd4 恢复默认头像清掉键

**用户资料与头像（`profile` 块）** · 主规格

- **WHEN** 用户对已有头像点「恢复默认」
- **THEN** 写回的配置里 `profile.avatar_path` 不存在，界面回到身份图案；若 `profile` 已无其它值，整个块也不写出
