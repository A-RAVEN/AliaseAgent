## ADDED Requirements

### Requirement: MCP 接入的用户文档

`Docs/user-guide/` SHALL 有一份 `mcp.md`，用中文写给没读过代码的人：这个功能是什么（模型能调用外部 MCP 服务端的工具）、在哪里配置（`~/.aliasagent/config.json` 的 `mcp` 块，**不是**界面里的某个页面）、怎么配（stdio 与 Streamable HTTP 两种写法的完整示例）、怎么确认它生效（工具名带 `mcp__<服务器>__` 前缀、聊天里的工具卡片、`mcp.status`）、失败时看到什么（启动日志里点名服务器与原因、调用失败时的可归因错误文案）、以及已知限制。`README.md` 的功能文档索引 SHALL 链接该文件（索引与目录双向一致，既有守卫 `test/unit/user_docs_test.dart` 核对）。

`Docs/user-guide/configuration.md` SHALL 写出 `mcp` 块的完整键表（`servers`、`command`、`args`、`env`、`cwd`、`url`、`headers`、`enabled`、`connect_timeout_ms`、`tool_call_timeout_ms`、`shutdown_timeout_ms`），含每项的默认值与范围，并给出一段可直接照抄的 JSON 示例。这些键 SHALL 与产品代码的配置解析路径双向一致：文档里当成配置键写出的每个键都必须能在 `lib/models/mcp_config.dart` / `lib/models/app_config.dart` 里找到，代码解析的每个键也必须在文档里出现（该文件因此 SHALL 被加进守卫的配置解析路径清单）。

文档 MUST NOT 声称一份固定的 MCP 工具清单（工具名是运行时从服务端发现的），MUST NOT 把 MCP 工具写进「本地工具」名单，MUST NOT 声称存在 MCP 管理界面；SHALL 说明 MCP 工具是**自动追加**的、不能（也不需要）写进模板的工具清单——写了会被当成未知工具报错。已知限制 SHALL 明确写出：MCP 工具由外部程序执行、工作区边界对它们无效、**没有沙箱也没有审批提示且不可撤销**；不支持 HTTP+SSE（`2024-11-05`）旧传输、不支持 MRTR（需要客户端输入的工具会直接失败）、不支持 resources / prompts / 订阅、不注入服务端 `instructions`；外部改动 `config.json` 需要重启应用/核心才生效；工具结果本版不做截断（超大结果会整段进入上下文）；旧版本应用保存配置会丢掉 `mcp` 块，升级/降级前应备份配置。

#### Scenario: 文档存在且被索引

- **WHEN** 读 `README.md` 的功能文档索引与 `Docs/user-guide/` 目录
- **THEN** `mcp.md` 存在且被索引链接，反向也没有指向不存在文件的条目（既有守卫的双向一致断言全绿）

#### Scenario: 配置键双向一致

- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** `mcp` 块的每个键都出现在 `configuration.md` 的 JSON 示例里，且文档里出现的这些键都能在产品代码的配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 不声称固定工具清单与管理界面

- **WHEN** 通读 `mcp.md`
- **THEN** 它把工具名描述成运行时发现（`mcp__<服务器>__<工具>` 形状），MUST NOT 列出任何具体的 MCP 工具名并当成产品自带工具，MUST NOT 描述一个并不存在的 MCP 管理页面

#### Scenario: 失败症状与已知限制写清

- **WHEN** 检查 `mcp.md` 的失败与限制段落
- **THEN** 其中写明「启动日志点名服务器与原因」「调用失败时可归因错误」「没有沙箱 / 没有审批 / 不可撤销」与 §「已知限制」列出的各项（HTTP+SSE、MRTR、resources/prompts、instructions、重启生效、不截断、旧版本丢块）
