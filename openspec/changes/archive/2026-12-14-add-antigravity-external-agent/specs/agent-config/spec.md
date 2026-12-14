## MODIFIED Requirements

### Requirement: Provider definition

配置里的每个 provider 条目 SHALL 是以下三类之一：**HTTP provider**（`kind` 缺席、空串或 `null`）、**Codex provider**（`kind: "codex"`）或 **Antigravity provider**（`kind: "antigravity"`）；其它非空 `kind` SHALL 被可归因拒绝并列出当前支持的类型，MUST NOT 被静默当作 HTTP。**模板侧零新字段**：`agent_types` 条目的 `provider` 字段 SHALL 仍必填且 SHALL 引用已定义的 provider 或内置目标 `@local/codex`、`@local/antigravity`；模板 MUST NOT 因 provider 是 Codex 型而允许 provider 缺席，MUST NOT 新增模板级 `kind`。

#### Scenario: 按类型校验执行字段
- **WHEN** 读取、保存或预检三类 Provider
- **THEN** HTTP provider SHALL 包含 `api_key`（必填）与 `base_url`（可选，默认该供应商的标准端点；存储值是 Providers 管理页归一化后的形式，既有规则不变）；Antigravity provider 的命令默认为 `agy`，超时、无网关字段和多条目的规则与 Codex 一致。Codex provider MUST NOT 要求 `api_key` / `base_url`，并 MAY 包含 `command`（字符串；显式配置优先，缺省/`codex` 走自动发现链）、`startup_timeout_ms`（整数，缺省 60000，范围 1000..600000）与 `shutdown_timeout_ms`（整数，缺省 5000，范围 100..60000）——后两者缺省/范围**复用** `lib/models/mcp_config` 的 MCP 连接/关闭超时常量，不另编数字。配置结构 MUST NOT 拒绝多个 Codex provider 条目（map 天然容纳），语义、文档与测试按单个 Codex provider 走——多条目没有被设计的用途（账号隔离在成员的 `CODEX_HOME`，不在 provider）；每个条目的 `command` 各自解析；HTTP provider 上出现这三个外部执行专属键 SHALL 被忽略并打一行日志，MUST NOT 影响 HTTP 行为。`AppConfig.fromJson` MUST NOT 因未知 `kind` 抛错或阻止应用启动；拒绝发生在 provider 保存 / 配置校验 / 候选预检。

#### Scenario: 目录来源与配置往返
- **WHEN** 加载或序列化带目录的 Provider
- **THEN** 每个 provider 条目 MAY 包含 `models`（模型目录条目数组）与 `discovered_at`（上次成功发现的 UTC ISO 8601 时间戳）；`models` / `discovered_at` 缺席时 SHALL 读作空目录、从未发现。HTTP provider 的目录来自既有 `GET /v1/models` 探测，Codex provider 的目录来自 `model/list` / `models_cache.json`（见 `provider-model-discovery` 的「Codex 型 Provider 的模型与档位发现」）；Antigravity 目录来自该目标的 ACP 账号会话，三种来源都遵守同一条目录回落规则：`models` 存在但不是数组 ⇒ 整体回落空目录并打一行点名原始值的日志；是数组时缺字符串 `id` 的条目逐条丢弃并各打一行日志。`toJson` SHALL 写回 `models` / `discovered_at`（有值时），HTTP provider 照旧写 `api_key` / `base_url`，两种外部 provider 写 `kind` / `command` / 两个超时并 MUST NOT 写 `api_key` / `base_url`。

#### Scenario: 读取 HTTP provider 配置

- **WHEN** 一个 Anthropic provider 配置了 `api_key` 与 `base_url`
- **THEN** 运行时仍按既有规则解析该 provider 的 API key 与端点，供引用它的模板使用

#### Scenario: HTTP provider 缺 API key

- **WHEN** 一个 HTTP provider（无 `kind`）没有 `api_key`
- **THEN** 系统 SHALL 在启动或候选预检时显示错误，点名该 provider 缺凭据

#### Scenario: 旧 HTTP provider 条目

- **WHEN** 一个 provider 条目只有 `api_key` 与 `base_url`（旧版本写出）
- **THEN** 它以空目录、`discovered_at` 缺席加载，所有既有行为不变

#### Scenario: 坏目录条目逐条回落

- **WHEN** 一个 provider 的 `models` 数组里有一个条目缺字符串 `id`
- **THEN** 该条目被丢弃并打一行点名原始值的日志，其余条目照常加载，序列化写回存活目录

#### Scenario: Codex provider 不需要 api_key/base_url

- **WHEN** 配置里有一个 `{"kind":"codex","command":"C:\\...\\codex.exe","startup_timeout_ms":60000}` 的 provider，没有 `api_key` / `base_url`
- **THEN** 该 provider 正常加载；`config.get` 的脱敏视图带 `kind` / `command` / 超时，不带密钥；模板可以用它的名字作为 `provider`

#### Scenario: Codex provider 字段往返（多条目不被拒绝）

- **WHEN** 配置里出现两个 Codex provider（各自不同的 `command`），保存并重新读取
- **THEN** 结构不拒绝、不合并：两个条目的 `kind` / `command` / 两个超时逐字保留；`toJson` 不写 `api_key` / `base_url`；两个条目各自解析自己的命令（语义按单个 Codex provider 走，见要求正文）

#### Scenario: 未知 provider kind 被拒绝

- **WHEN** 一个 provider 条目的 `kind` 是 `"gemini"`（本版未实现）
- **THEN** provider 保存 / 配置校验拒绝它，错误点名 `gemini` 并列出 `codex` 和 `antigravity`；MUST NOT 被当作 HTTP provider 使用

#### Scenario: HTTP provider 上的 Codex 专属键只忽略不生效

- **WHEN** 一个没有 `kind` 的 provider 写了 `command` 或两个超时
- **THEN** 该 provider 仍按 HTTP 路径工作；日志有一行点名这些键被忽略（不静默吞掉）

#### Scenario: 两种外部类型并存并改名
- **WHEN** 用户保存 HTTP、Codex 和两个使用不同命令的 Antigravity 条目，再改名其中一个
- **THEN** 模板引用跟随改名，两个命令与超时独立往返，外部条目无网关密钥或地址，HTTP 凭据与 Codex 目录保持不变

#### Scenario: 内置名称已被历史配置占用
- **WHEN** 老配置含名为 `@local/antigravity` 的用户条目
- **THEN** 旧模板继续引用原条目，内置目标不得覆盖它或产生同名歧义，用户仍可通过其他名称登记 Antigravity
