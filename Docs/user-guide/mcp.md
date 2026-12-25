# MCP 服务器（让模型调用外部工具）

> 对应 change：`add-mcp-client`。协议细节（版本、传输、消息形状）记在 `Docs/MCPDoc.md`。

## 这是什么

MCP（Model Context Protocol）是外部工具的事实标准。AliasAgent 可以当 **MCP 客户端**：
在配置文件里写几个外部服务器，应用启动后连上它们、把服务端的工具发现出来、翻成普通工具
交给模型。模型调用时，应用把请求转发给那个服务器，再把结果回喂给模型。

三件事要先明白：

- **工具是运行时发现的，不是产品自带的固定清单**。服务器给什么就有哪些工具；服务器离线，
  它的工具就消失。公开名固定是 `mcp__<服务器名>__<工具原始名>`（`mcp__` 之后是你在配置里
  起的服务器名，再后面是服务端自己的工具名）。
- **模型端点不需要支持 MCP**。协议由 AliasAgent 自己完成，模型只看到普通工具（本产品的
  DeepSeek 兼容端点会忽略 mcp_servers，所以这条路是唯一可行的）。
- **两代协议都支持**：2026-07 之后的 "modern" 服务端（没有握手、逐请求带版本）与旧版
  "legacy"（`initialize` 握手）都能连；版本与时代由客户端自己协商，不需要你配置。

## 在哪里配置

告诉成员要接入哪项服务、接入后要办什么即可。模板仍用 `mcp_register` 管理注册权限。成员实际调用时，本机程序用 `mcp_register_stdio`，需要服务名、命令和启动参数列表。独立无参服务填空列表。通过 Node 启动时，把脚本路径和服务参数按顺序放在 `args` 中。HTTP 服务用 `mcp_register_http`，需要服务名和网址。查询和注销沿用 `mcp_list` 和 `mcp_unregister`。注册和注销会持久修改 `~/.aliasagent/config.json` 的 `mcp.servers`。成员还要满足模板、成员工具子集和群任务授权。旧模板不会自动增加管理权限。也可以用[本机 CLI](agent-management-cli.md#管理-mcp-服务)。

**只注册可信的服务。** stdio 会以本机用户权限启动程序，没有沙箱或批准提示。注销只能停止后续使用，已经产生的外部影响无法撤销。凭据应在受控环境配置，避免通过聊天提供。URL、环境变量和请求头可能包含敏感信息，配置文件按原值保存。

把服务名写入 `name`，和 `command`、`args`、`cwd`、`env` 或 `url`、`headers` 放在同一层。用 `enabled: false` 可先保存为禁用。同名注册替换整条配置。查看 `state` 判断结果。

| 结果 | 含义 |
|---|---|
| `ok=false` | 未保存。检查服务名、传输参数或权限 |
| `connected` | 已发现服务，`tools` 列出可用公开名。网关下一次请求可用，已运行的外部客户端要等下一次工具桥装配 |
| `failed` | 已保存，启动或发现失败。查看 `error`，修正后重新注册或注销 |
| `disabled` | 已保存，服务未启动 |
| `superseded` | 等待期间这次注册已被取代，请用 `mcp.status` 读回 |
| `removed` | 服务条目及调用路由已移除 |

也可以直接编辑配置文件。

- Windows 上路径通常是 `C:\Users\你的名字\.aliasagent\config.json`。
- **界面里没有 MCP 管理页**：本版不做管理界面，状态看日志、聊天里的工具卡片，或调
  `mcp.status`（无头核心的 JSON-RPC 方法）。
- 改完这个文件要**重启应用**（或重启无头核心）才生效。应用里改 Provider / 模板触发的
  "保存配置"会**保留** `mcp` 块并按服务器差异原地重连，但手改文件本身不会热加载。

## 怎么配

### stdio：在本机起一个子进程

```json
{
  "mcp": {
    "servers": {
      "filesystem-server": {
        "command": "npx",
        "args": ["-y", "@modelcontextprotocol/server-filesystem", "E:\\work"],
        "env": {"EXPLICIT_KEY": "value"},
        "cwd": "E:\\work",
        "enabled": true
      }
    },
    "connect_timeout_ms": 60000,
    "shutdown_timeout_ms": 5000
  }
}
```

- `command` 是必填的可执行文件（Windows 上的 `.cmd` / `.bat` 会经 shell 解析，所以
  npx、uvx 这类可以直接写）。
- `args` 是字符串数组，`env` 是字符串映射（合并到"清洗过的父环境"上：父环境里名字含
  KEY / TOKEN / SECRET / PASSWORD 的变量不会传给第三方进程），`cwd` 是工作目录。
- 服务器进程的 stderr 会逐行进日志（前缀 `[MCP:<服务器名>]`），它不是错误信号。
- 关闭顺序是"关 stdin → 等它自行退出（不超过 `shutdown_timeout_ms`）→ 强制终止"；
  Windows 上强制终止会**杀整棵进程树**，不留孤儿。

### Streamable HTTP：连一个远程单端点

```json
{
  "mcp": {
    "servers": {
      "remote-server": {
        "url": "https://example.com/mcp",
        "headers": {"Authorization": "Bearer YOUR_TOKEN"},
        "enabled": true
      }
    },
    "connect_timeout_ms": 60000,
    "shutdown_timeout_ms": 5000
  }
}
```

- **传输由字段推断**：有 `url` ⇒ Streamable HTTP；有 `command` ⇒ stdio。
  两者都给、或两者都不给 ⇒ 该项被**拒绝并在日志里点名**该服务器与原因，其它服务器照常连接。
- `headers` 是自定义请求头。与协议必需头同名时**必需头胜出**，并留一行日志（不静默覆盖）。
- 本版**不做**已弃用的 HTTP+SSE（2024-11-05）传输。

### 配置键与默认值

| 键 | 在哪一层 | 含义 | 默认值 / 范围 |
|---|---|---|---|
| `servers` | `mcp` | 服务器表，键是服务器名：只允许字母、数字、`_`、`-`，1..32 个字符 | 不写 = 没有服务器 |
| `command` | 每个 stdio 服务器 | 可执行文件 | 必填（stdio） |
| `args` | 每个 stdio 服务器 | 参数数组 | 空数组 |
| `env` | 每个 stdio 服务器 | 额外的环境变量 | 空映射 |
| `cwd` | 每个 stdio 服务器 | 子进程工作目录 | 不写 = 应用当前目录 |
| `url` | 每个 HTTP 服务器 | 单端点地址 | 必填（HTTP） |
| `headers` | 每个 HTTP 服务器 | 自定义请求头 | 空映射 |
| `enabled` | 每个服务器 | 关掉后保留配置但不连接 | true |
| `connect_timeout_ms` | `mcp` | 连接 / 版本协商 / 工具发现的超时 | `60000`，范围 `1000..600000` |
| `tool_call_timeout_ms` | `mcp` | 单次工具调用的总时限 | 缺省不限时。设置时填写至少 1000 的整数毫秒数，须能由客户端与计时器精确表示 |
| `shutdown_timeout_ms` | `mcp` | 关闭时等子进程自行退出的上限 | `5000`，范围 `100..60000` |

不设置 `tool_call_timeout_ms` 时，工具安静运行也可以继续等待。已有的 `120000` 仍表示 2 分钟，`900000` 表示 15 分钟。停止等待或断线后，请先核对服务端结果，避免重复执行。连接、握手、目录每一页以及关闭进程仍有各自的等待保护。

使用 `scripts/aliasagent.cmd --profile dev call mcp.status` 查看实际生效的 `timeouts` 和配置提醒 `warnings`。其中 `tool_call_timeout_ms` 显示为 `null` 表示未设置总时限。想取消原有时限时，删除配置里的这个字段。

超时写成非整数或越界时**回落到默认值并留一行日志**（不拒绝启动）。`mcp` 块缺席、为空、
或 `servers` 为空，行为与没有这个功能时**完全一致**。

## 怎么确认生效

1. **看工具名**：模型可用的工具里会出现 `mcp__<服务器>__<工具>` 形状的名字；聊天里的
   工具卡片显示的就是这个名字，展开能看到真实入参与结果。
2. **看日志**：启动时逐条打印 `[MCP] <服务器> connecting ...` / `connected (era=... 
   version=... tools=N)` / `failed: <原因>` / `reconnected` / `closed`。
3. **调 `mcp.status`**（无头核心 JSON-RPC，无参数）：返回的 `servers` 数组每项含
   `name`、`transport`、`state`（`disabled` / `connecting` / `connected` / `failed`）、
   `era`（`modern` / `legacy`）、`protocolVersion`、`toolCount`、`lastError`、
   `lastConnectedAt`。没配置时返回空表（不是错误）。
4. **启动后不一定立刻有**：连接与工具发现和启动流程**并发**进行，不挡发送。所以**第一轮**
   请求里可能还没有这个服务器的工具，发现完成后的**下一轮**才有 —— 这是正常状态，不是
   错误，界面上也不会显示"工具未就绪"。

## 失败时看到什么

| 现象 | 含义 / 怎么办 |
|---|---|
| `无法启动命令，请检查程序是否存在及执行权限` | 核对程序、路径和工作目录 |
| `探针超时 N ms，initialize 失败` | 客户端会给忽略探针的旧服务器留出握手机会。握手和目录每一页分别使用 `connect_timeout_ms` 窗口，重复游标会停止发现 |
| `服务协议版本不兼容` | 核对服务端支持的协议版本。连接状态不会回显原始握手错误 |
| `ok=false` | 核对名字、字段类型及传输。stdio 和 HTTP 字段不能混用 |
| 调用失败 `MCP <服务器>: -32602 Unknown tool: ...` | 服务端自己拒绝了这个名字：工具可能已从服务端移除，重启/重连后重新发现 |
| 调用失败 `MCP <服务器>: tools/call "<原始名>" timed out after N ms` | 超过 `tool_call_timeout_ms`；N 就是你配置的值 |
| 调用失败 `MCP <服务器>: tool "..." requires client input (MRTR), unsupported` | 该工具要求多轮交互（MRTR），本版不支持，直接失败（不会假装成功） |
| 工具结果里出现 `[image omitted: ...]` / `[audio omitted: ...]` / `[resource link: ...]` | 服务端返回了本版不转发的内容块：给的是**可见占位**（含类型与字节数），不是静默丢弃 |
| 某一轮调用报 `MCP <服务器>: tool "..." is not available: 重连失败：...` | 服务器断线且这一次重连没成功。下一次调用会再试一次（只重连一次，不后台狂试） |

## 已知限制

- **MCP 工具由外部程序执行**：stdio 服务器是你启动的一个**本机进程**，以你的权限运行；
  HTTP 服务器在远端。它们**不受工作区边界约束**（工作区只约束本产品自己的文件工具）。
- **没有沙箱、没有审批、不可撤销**：这是本产品"零审批全权限"的设计取舍，不是缺陷，也不
  打算在后续版本里补确认弹窗。工具说明里已经如实告诉模型这一点。
- **不支持 HTTP+SSE（2024-11-05 旧传输）**：只支持 stdio 与 Streamable HTTP。
- **不支持 MRTR / elicitation / sampling / roots**：需要客户端交互的工具会直接失败。
- **不支持 resources / prompts / 订阅（`listChanged`）**：只用 `tools/list` 与 `tools/call`。
- **不注入服务端 instructions**：服务端返回的说明文字不会进系统提示词（只出现在日志与
  协议结果里）。
- **外部改 `config.json` 需要重启**才生效；应用内保存配置会按服务器差异原地重连，但不会
  去监视文件。
- **工具结果不做截断**：服务端返回多大就进上下文多大（图片/音频只给占位）。超大结果可能
  挤占上下文，这是本版明确的取舍。
- 使用注册工具或本机管理命令无需重启。移除服务后旧调用会被拒绝。
- **工具名会被归一化**：原始名里有 `[A-Za-z0-9_-]` 之外的字符时，公开名把那些字符换成
  `_` 并追加 12 位哈希后缀（保证不超长、不撞名）；**原始名写在工具描述的第一行**，
  调用时发回给服务端的永远是原始名。
- **MCP 工具不能写进模板的工具清单，也不需要写**：它们总是自动追加到每次请求（与
  `load_skill` 同一口径）。写进模板会被当成未知工具而报错（它不在本地工具目录里）。
- **旧版本应用保存一次配置会丢掉 `mcp` 块**（与 `profile` / `core` 块同一条降级边界）。
  升级或降级前先备份 `config.json`。

### 服务调用与资源读取的区别

mcp.status 的 capabilities 按连接返回公开名、内部名和可核对的读取契约。没有读取契约时，普通工具执行成功只证明调用成功。本机参考文件服务按实际程序、安装包入口和发现的工具声明识别，其他服务支持与请求地址相符的内嵌文本资源。列表、链接、错误占位、歧义结果不能证明读取了指定文件。批量读取以实际成功目标为准。修改超时不重启现有服务，在途调用仍按原值执行。替换服务、改变定义及撤销权限仍会影响工作依据。

群主需要指定服务读取某个文件时，可在同一项工作的 `requiredResults` 中分别写 `{"serviceName":"records"}` 和 `{"serviceName":"records","path":"D:/inbox/notes.txt"}`。前者要求接入，后者要求从该服务读到指定资源。使用已经连接的服务时可以只写后者。若还要限定具体方法，继续用 `tool` 和 `target` 指定准确的公开工具和目标。两种写法分项使用，均不授予执行权限。
