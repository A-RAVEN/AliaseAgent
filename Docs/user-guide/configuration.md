# 配置

## 这是什么

AliasAgent 的全部设置都放在一个 JSON 文件里：

```
~/.aliasagent/config.json
```

Windows 上 `~` 是你的用户主目录（`%USERPROFILE%`，例如 `C:\Users\你的名字`），所以完整路径通常是：

```
C:\Users\你的名字\.aliasagent\config.json
```

这个文件分三块：**供应商**（连哪个模型服务、用什么 key）、**agent 类型**（用哪个模型、带哪些工具、上下文多大）、**搜索服务**（联网搜索用哪家）。

在「设置 → 模板配置」中可以查看、添加和修改模板。保存后写回配置文件的 `agent_types` 段。操作见 [Agent 模板](agent-templates.md)。

在「设置 → Provider 配置」中可以新增、编辑、改名、删除 Provider，点「探测」获取网关的模型目录。操作见 [Provider 与模型目录](provider-models.md)。

## 在哪用

- **第一次启动**：Windows 桌面版检测到本地 Codex 时，可直接点「使用本地 Codex」创建默认模板。选择网关时，会进入两步向导：第一步问 Provider 名字、网关地址与密钥，第二步**当场探测网关的模型目录**并从目录里选模型（没有窗口输入这一步——上下文窗口也取自目录）。
- **改 Agent 模板**：用「设置 → 模板配置」（不用重启；保存后**推理强度**从下一条消息起对运行中的对话生效，其余字段对之后创建或恢复的实例生效）。
- **改 Provider（增删改、探测模型目录）**：用「设置 → Provider 配置」（保存后立即写回文件；之后创建或恢复的实例使用新 Provider 配置）。
- **改搜索、spill 或没有界面入口的模板字段**：直接用文本编辑器改上面那个文件，然后**重启应用**（这些段只在启动时读一次）。

## 怎么操作

### 第一次启动的对话框（两步向导）

| 界面上看到的 | 填什么 |
|---|---|
| 第 1 步：`Provider 名称`（默认 `magpie`，可改） | 这份配置里这个供应商的名字；模板用这个名字引用它 |
| 第 1 步：`网关地址`（默认 `http://127.0.0.1:3425`，可改） | 模型服务的地址；填 `http://127.0.0.1:3425/v1` 这类带尾部 `/v1` 的地址也能存（会自动归一化） |
| 第 1 步：`API Key`（遮蔽输入，默认预填 `magpie`，可改） | 你的模型服务 key；magpie 网关的密钥约定就叫 magpie |
| 第 1 步的 `下一步` | 检查名字/地址/密钥后进入第 2 步并**当场探测**网关目录；校验失败停在第一步并保留输入 |
| 第 2 步：`模型` 下拉 | 探测成功后才出现，缺省是目录**第一项**（网关给什么顺序就是什么顺序，本产品不排序）；显示网关给的 `display_name`，存的是模型 id，可以改选。模型名与上下文窗口都从这次探测的目录来 |
| 第 2 步的 `Start` | 探测成功且目录非空后才保存并进入界面；探测失败或目录为空时 `Start` 不会完成向导，红字写明原因（例如 `探测失败：连接失败：Connection refused`） |

整条向导在两步都成功之前不能关闭（点对话框外面也不会关）。**选择网关的首启流程要求网关可达**：探测不通就完不成首启——这是"模型名与窗口都从目录读"的必然代价。先起网关（或到 「设置 → Provider 配置」探测成功）再来走向导。补问（已有配置、只是缺密钥等）会跳过第 1 步的默认值猜测，把名字与地址预填成 `general` 实际在用的 Provider；密钥不回显，需要重新输入；补问**不碰**已有模板的模型与窗口字段。

按 `Start` 之后，应用会写出这样一份配置（供应商名默认是 `magpie`，可以改；默认地址是 `http://127.0.0.1:3425`、默认密钥预填 `magpie`；模型 = 探测到的目录第一项；工具给当前**十一项基础工具**；目录与 `discovered_at` 在同一次保存里写回；**没有** `max_context_tokens` 键——缺席表示"窗口从目录读"）：

```json
{
  "version": 1,
  "providers": {
    "magpie": {
      "api_key": "magpie",
      "base_url": "http://127.0.0.1:3425",
      "models": [
        {"id": "deepseek/deepseek-flash", "display_name": "DeepSeek-V4.1-Flash", "context_window": 1048576, "modalities": {"input": ["text"], "output": ["text"]}}
      ],
      "discovered_at": "2026-11-10T05:55:07.397859Z"
    }
  },
  "agent_types": {
    "general": {
      "provider": "magpie",
      "model": "deepseek/deepseek-flash",
      "system_prompt": "You are a helpful assistant.",
      "tools": ["read_file", "write_file", "edit_file", "list_dir", "get_current_time", "glob_file", "grep_file", "read_image", "run_command", "read_spill", "spawn_subagent"]
    }
  }
}
```

> 上例里的模型 id 只是**示例**（它来自你那天的网关目录）。产品里没有任何硬编码模型串或写死的窗口长度：模型是探测结果的第一个条目，窗口是目录条目里的 `context_window`。

> 旧版首启给 general 写入的两项工具会在迁移时升级为十一项基础工具，并显示提示。现在用模板编辑器给 general 明确选回这两项，应用会自动记录这次选择，重开后仍只提供这两项。对应配置片段如下。

```json
{
  "tools": ["read_file", "list_dir"],
  "tools_explicit": true
}
```
>
> 上一版的十项完整默认清单（也就是少了 `spawn_subagent` 的那份）**不会**自动升级：它和"你主动删掉了 `spawn_subagent`"在文件里完全一样，应用无法区分。要让某个模板用上子 Agent，请在 「设置 → 模板配置」里显式勾选（见 [子 Agent](agent-subagents.md)）。

### 手写一份完整配置

下面是**所有**能填的键。没写的键用括号里的默认值。

```json
{
  "version": 1,
  "providers": {
    "magpie": {
      "api_key": "你的 key",
      "base_url": "http://127.0.0.1:3425",
      "models": [],
      "discovered_at": "2026-11-04T02:00:00.000Z"
    }
  },
  "agent_types": {
    "general": {
      "provider": "magpie",
      "model": "deepseek/deepseek-flash",
      "system_prompt": "You are a helpful assistant.",
      "tools": ["read_file", "write_file", "edit_file", "list_dir", "glob_file", "grep_file", "get_current_time"],
      "thinking_effort": "medium",
      "max_context_tokens": 200000,
      "compaction_threshold_percent": 25,
      "compaction_wait_threshold_percent": 75,
      "standing_requirements": ["不要删我的文件"],
      "input_modalities": ["text", "image"],
      "avatar_path": "C:\\Users\\你\\.aliasagent\\attachments\\face.png"
    }
  },
  "search": {
    "deepseek": {
      "api_key": "不写就用 providers 里那把（前提：地址指向 DeepSeek）",
      "base_url": "https://api.deepseek.com/anthropic",
      "model": "deepseek-v4-flash"
    },
    "zhipuai": {
      "api_key": "搜索服务的 key",
      "search_engine": "search_std"
    },
    "kimi": {
      "api_key": "搜索服务的 key",
      "model": "kimi-k2-turbo-preview"
    },
    "searxng": {
      "base_url": "http://localhost:8888"
    }
  },
  "tool": {
    "parallel_max": 0
  },
  "core": {
    "port": 16705,
    "health": {
      "ping_interval_ms": 5000,
      "ping_timeout_ms": 3000,
      "ping_failures": 3,
      "heartbeat_interval_ms": 5000,
      "model_stall_ms": 60000,
      "incident_keep": 20,
      "auto_restart": true,
      "auto_restart_cooldown_ms": 600000
    },
    "debug_hooks": false
  },
  "browser": {
    "screenshot": {
      "quality": 60,
      "max_width": 1280,
      "interval_ms": 1000
    }
  },
  "profile": {
    "avatar_path": "C:\\Users\\你\\.aliasagent\\attachments\\me.png",
    "user_id": "alice"
  }
}
```

> 上面的 `max_context_tokens` 是**可选的覆盖值**：不写就以网关目录的 `context_window` 为准；写小了也不会生效（目录优先，只会多一行"覆盖值被忽略"的日志）。真正需要它的场合只有一个：这个 Provider 没探测过、或目录里没有这个模型。

### 生成图片的 Provider 和模型

在「设置 → Provider 配置」保存网关或点“探测”会查询聊天目录和 `/v1/models?kind=image`。生图目录依据明确的图片生成能力识别模型，探测不消耗生成额度。首次收到空列表会显示“未能确认”。同一地址和凭据曾验证过分类查询时，后续空列表才表示 0 个模型。更换地址或密钥后会重新验证。

在全局工具设置中，从汇总列表直接选择生图模型，每项会显示来源 Provider。模板勾选 `generate_image` 后可以跟随全局，或为这个角色固定目标。全局修改从下一次跟随调用生效，模板覆盖在实例创建或恢复时生效。界面支持在兼容网关目录未列出所需模型时手填完整 ID，包括 ID 中的斜杠。固定模型无法使用时，错误中会显示目标和原因。

通过管理 CLI 可用 `config.get` 读取每个 Provider 的 `provider_id`、`image_models`、`image_discovery_status` 和最近成功时间 `image_discovered_at`。全局配置键为 `image_generation_default`，模板持久化键为 `image_generation_model`。这两处都只保存稳定 Provider ID、完整模型 ID 和选择来源，凭据仍由 Provider 管理。用 `imageGeneration.setDefault` 提交下列 JSON，将 ID 替换成从 `config.get` 读到的值。清除默认用 `{"target":null}`。

```json
{"target":{"provider_id":"替换为 Provider ID","model":"qwen-token-plan/qwen-image-3.0-pro","source":"catalog"}}
```

模板使用 `template.patch` 的 `changes.imageGenerationModel` 设置同形对象。手填选择用 `source: "manual"`；提交 `imageGenerationModel: null` 恢复跟随全局。派生时省略该字段会保留源模板选择，Provider 改名会保留原身份。旧模板需要显式勾选生成工具才可使用。

### 生成视频的 Provider 和模型

视频生成是独立的默认目标与模板覆盖，不和生图、视频输入能力混用。候选只能来自明确的视频生成声明：模型目录 `modalities.output` 包含 `video` 的模型，或 Provider 配置里显式列出的专用生成目录 `video_models`（完整模型 ID 数组）。`modalities.input` 含 `video`、只在名字里带 video、`image_models` 和 `video_analysis_default` 都不会被当作生成能力；外部 Codex / Antigravity Provider 也不参与。固定候选按稳定 `provider_id` 与完整模型 ID 去重，同名模型不同来源各自列出。

网关默认路由只在有单独依据时列出：在全局视频设置点服务名检查视频模型，探测到非空的结构化默认值，或在 Provider 配置里显式写 `"video_generation": true`。每个服务最多列出一个默认项，目标写作 `{"provider_id":"…","model":"","source":"default"}`，界面明确显示为“网关默认路由（不指定模型）”，不冒充固定模型；仅有工具存在或可省略的 model 字段不能启用默认路由。

`config.get` 返回 `video_generation_default`（已设置时只含 `provider_id`、`model`、`source`，不含凭据或私有 note）、`video_generation`（`candidates` 每项含 `provider_id`、`provider`、`model`、`source`、`label`、`default_route`、`available`、`reason`，以及 `default` 的 `target`、`available`、`reason`）和 `providers[*].video_models`。用 `videoGeneration.setDefault` 提交下列 JSON，将 ID 替换成从 `config.get` 读到的值，清除默认用 `{"target":null}`：

```json
{"target":{"provider_id":"替换为 Provider ID","model":"video-provider/example","source":"catalog"}}
```

手填入口用 `source: "manual"` 并要求完整的 `provider/model`；网关默认路由用 `source: "default"` 且 `model` 必须为空。目标目录不列出、Provider 已删除、只支持视频输入、未声明视频生成能力等禁用原因会在保存时拒绝，或在 `config.get` 的 `available:false` 与 `reason` 中说明；不会切换到另一个来源或全局值。模板使用 `template.patch` 的 `changes.videoGenerationModel` 设置同形对象，传 `null` 恢复跟随全局，省略时派生保留源模板选择，旧 `image_generation_default` / `image_generation_model` 与 `video_analysis_default` 保持不变。

保存设置和目录探测不提交任何生成请求。实际生成可能计费；未确认真实视频服务与授权前，配置读回和本地协议回归不能证明视频已生成。Magpie 适配器按 `tools/list` 声明提交、查询、首帧与下载能力，当前版本没有视频取消工具（取消声明为不支持并保留原因）；它只接受同源 `/v1/videos/<id>/content` 的已验证结果，响应只读 `result._meta`，首帧只接受 `data:image/...;base64,...`，不提交文件路径、外部 URL、正文或签名链接。

### Codex 型 Provider（外部 harness）

把 Codex 这类**外部 agent harness** 当成一种特殊 provider：用 `kind: "codex"` 的 provider 建普通模板，模板仍按 provider 名字引用（模板侧没有新字段）。它不需要 `api_key` / `base_url`；模型与思考档位来自 Codex 自己（`model/list`，失败时回退 `<当前数据根>/codex/models_cache.json`）。完整用法、限制与失败症状见 [外部 harness agent](external-harness-agent.md)。

```json
{
  "version": 1,
  "providers": {
    "codex-local": {
      "kind": "codex",
      "startup_timeout_ms": 60000,
      "shutdown_timeout_ms": 5000,
      "models": [
        {"id": "gpt-6.2-sol", "display_name": "GPT 6.2 Sol", "modalities": {"input": ["text"], "output": ["text"]}, "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}], "default_reasoning_effort": "high"}
      ],
      "discovered_at": "2026-12-04T00:00:00.000Z"
    }
  },
  "agent_types": {
    "codex-writer": {
      "provider": "codex-local",
      "model": "gpt-6.2-sol",
      "thinking_effort": "high",
      "system_prompt": "你是一名严谨的技术写作者。",
      "prompt_composition": null
    }
  }
}
```

> 上面的 `command` 只是**示例**：MSIX 商店包的 `InstallLocation` 含版本号，商店一更新就变；产品**不会**写死它 —— 不写这个键时每次启动现解析。只有想指定自己的安装路径时才写 `command`。

| 键 | 在哪一层 | 含义 | 不写会怎样 |
|---|---|---|---|
| `version` | 顶层 | 配置格式版本，目前是 `1` | 按 `1` 处理 |
| `providers` | 顶层 | 供应商表，键名随便起（上面用了 `magpie`） | 没有可用供应商，发消息会报错 |
| `kind` | 每个供应商 | 供应商类型。**不写 / 空串 = HTTP provider**（走网关地址 + 密钥）；`codex` = 外部 Codex harness（Codex CLI 在自己的进程里跑，不用网关地址与密钥）。其它非空值会在保存 / 配置校验 / 候选预检三处被**可归因拒绝**并列出当前支持的类型（`codex`），不会被静默当成 HTTP | HTTP provider |
| `command` | Codex provider | 日常版及开发版使用已验证的官方 Codex 桌面程序。省略或填 `codex` 即可。显式路径必须与当前已注册的官方程序一致。安装目录可能随更新变化，建议留空。 | 自动发现 |
| `startup_timeout_ms` | Codex provider | 启动 / 握手等待上限（毫秒）。缺失或非法（非整数 / 越界）回落 `60000` 并留一行日志；范围 `1000..600000`。对 HTTP provider 不适用 | `60000` |
| `shutdown_timeout_ms` | Codex provider | 关闭外部进程与等待取消中断的上限（毫秒）。缺失或非法回落 `5000` 并留一行日志；范围 `100..60000`。缺省与范围复用 `kMcpDefaultShutdownTimeoutMs` 等 MCP 关闭常量。对 HTTP provider 不适用 | `5000` |
| `api_key` | 每个 HTTP provider | 模型服务的 key | HTTP provider 必填，缺了会报数据结构错误；Codex provider 不需要（也不写回） |
| `base_url` | 每个 HTTP provider | 服务地址 | HTTP provider 空字符串；Codex provider 不需要（也不写回） |
| `models` | 每个供应商 | 模型目录快照：HTTP provider 来自上一次"探测"从网关 `GET /v1/models` 取回的条目数组；Codex provider 来自 `model/list`（失败回退 `<当前数据根>/codex/models_cache.json`）。没探测过就不写这个键（按空目录读） | 空目录（「设置 → Provider 配置」显示"未探测"） |
| `discovered_at` | 每个供应商 | 上一次探测成功的时刻（UTC ISO 8601）；没探测过就不写这个键 | 从未探测 |
| `agent_types` | 顶层 | agent 模板表；每个会话按自己保存的模板名选一个（历史会话没有记录时用 `general`）。每个会话用的模板名保存在数据库 `sessions.agent_type` 列里 | 会话引用的模板不存在时，创建 Agent 失败并显示模板名，不会悄悄改用 `general` |
| `provider` | 每个 agent | 用哪个供应商（对应 `providers` 里的键名） | 必填；引用了未定义的 provider 会拒绝创建实例 |
| `model` | 每个 agent | 模型名 | 必填 |
| `system_prompt` | 每个 agent | 系统提示词 | 空字符串 |
| `prompt_composition` | 每个 agent，可选 | 场景 ID、角色卡及有序片段的版本引用。通过桌面或管理 CLI 选择，正文保存在当前环境的素材库。实例创建时保存实际组合。 | 省略时使用原有提示词 |
| `tools` | 每个 agent | 允许模型调用的工具名清单；只能写工具目录里存在的名字 | 空清单（模型没有工具可用）；写了不存在的工具会拒绝创建实例并列出名字 |
| `thinking_effort` | 每个 agent | 思考强度：low、medium、high、xhigh、max 之一；其它值按"关闭"处理 | 关闭（不传） |
| `max_context_tokens` | 每个 agent | **窗口的覆盖值**（可选，正整数）。生效窗口的规矩：所属 Provider 的目录里该模型有正数 `context_window` ⇒ **一律以目录为准**（这个覆盖值会被忽略并打一行日志点名）；目录缺失（没探测 / 目录没这个模型 / 值非正）⇒ 用这里的正整数；两者都没有 ⇒ **拒绝创建 Agent** 并显示模板名 | 缺席是**合法**状态（= 窗口从目录读）。只有"目录也拿不到、又没写覆盖"时才会拒绝创建；不再因为缺这个键弹任何对话框 |
| `compaction_threshold_percent` | 每个 agent | 压缩阈值百分比，1 到 100 的整数 | 用 25 |
| `compaction_wait_threshold_percent` | 每个 agent | **等待**阈值百分比，1 到 100 的整数：这一轮要发出去的内容占模型总上下文超过这个比例时，才等压缩做完再发（见 [上下文压缩](context-compaction.md)） | 用 75 |
| `standing_requirements` | 每个 agent | 你写死的目标，压缩时不许丢掉 | 空清单 |
| `input_modalities` | 每个 agent | 这个模型能吃哪些输入：一个数组，取值只能是 text 和 image。**不写 image，贴进来的图片就不会发给模型**，界面上会提示"模型未声明图片输入，本次没有发送图片" | `["text"]`（只有文字） |
| `avatar_path` | 每个 agent | 模板头像（可选）：附件目录内一张图片的**绝对路径**。界面在模板页、该模板的成员卡片与消息气泡里显示它；取不到文件字节时回落身份图案 | 不画上传图，按实体 id 画身份图案 |
| `profile` | 顶层 | 用户资料块（可整块不写） | 用户头像按常量种子画身份图案 |
| `avatar_path` | `profile` 下 | 用户头像（可选）：与模板头像同一套规则（附件目录内的绝对路径） | 没有用户头像 |
| `user_id` | `profile` 下 | 用户标识，用作身份图案的哈希种子；同时决定 `config.get` 返回的实际生效种子 | `local-user`（产品内置常量，界面不会自动写回一个） |
| `spill` | 顶层 | 工具输出的落盘与预览配置（整块都可以不写） | 用下表里的缺省值 |
| `grace_ms` | `command` 下（`command.grace_ms`） | 命令转后台前的同步等待毫秒数，1–600000。桌面 Agent 模板页可调，下一条生效 | 5000 |
| `preview_chars` | `spill` 下（完整键名 `spill.preview_chars`） | 工具输出太长时，结果里**头尾各留多少字符**（其余写进 spill 文件、靠 `read_spill` 按字节读回）。判"要不要省略"的阈值是它的 2 倍：头 1000 + 尾 1000 = 2000，超过 2000 字符才省略。适用工具：`run_command` 的标准输出/标准错误、`web_fetch` 的正文、`load_skill` 的技能内容 | 1000 |
| `tool` | 顶层 | 只读工具并行执行的配置（整块都可以不写） | 用下表里的缺省值 |
| `parallel_max` | `tool` 下（完整键名 `tool.parallel_max`） | 同一轮里**最多同时启动几个只读工具**：`0` = 不设上限（模型发几个就同时跑几个）；正整数 = 按这个数把一段只读调用分批，批与批之间按顺序执行，交付顺序不变。它在**启动时读一次**，改完要重启应用；正整数值会随配置保存写回 `tool` 块 | 0（不设上限） |
| `core` | 顶层 | 无头核心的固定端口配置（整块都可以不写） | 用下表里的缺省值 |
| `core.port` | `core` 下（完整键名 `core.port`） | 无头核心监听的**固定端口**：1–65535 的整数。Windows 桌面壳与手工启动的核心都按 `--port` > `core.port` > 环境默认值（日常 16705、开发 16706）决定；端口被占时显式失败并点名改法（不会静默换端口）。值非法（字符串 / 0 / 负数 / 大于 65535）⇒ **回落默认值并留一行日志**（回落可见、不拒绝启动）。低端口（小于 1024）**只是容易与系统服务相撞、不推荐**（Windows 没有 Unix 式特权端口，不需要提权）。改完要重启壳/核心才生效 | 16705 |
| `core.health` | `core` 下 | 核心健康监控（心跳 / 假死探测 / 证据包 / 自动恢复）。整块都可以不写；写了哪几个键就生效哪几个，缺的键回落缺省并留一行日志。**壳在启动时读一次**，改完重启壳生效 | 用下面九行的缺省值 |
| `core.health.ping_interval_ms` | `core.health` 下 | 壳探测 `core.ping` 的间隔（毫秒），正整数 | 5000 |
| `core.health.ping_timeout_ms` | `core.health` 下 | 单次 `core.ping` 的超时（毫秒），正整数 | 3000 |
| `core.health.ping_failures` | `core.health` 下 | 连续失败多少次算「ping 这一路信号断了」：1–10 的整数 | 3 |
| `core.health.heartbeat_interval_ms` | `core.health` 下 | 核心写心跳文件的周期（毫秒）：1000–60000 的整数。**停更阈值是它的 3 倍**（派生，不可单独配置） | 5000 |
| `core.health.model_stall_ms` | `core.health` 下 | 模型流停滞的归因阈值（毫秒）：5000–600000 的整数。超过它没有收到新字节 ⇒ 核心写一行 WARN（点名 provider/model/用途/已等待/已收字节），**只归因、不中止** | 60000 |
| `core.health.incident_keep` | `core.health` 下 | 事件包保留份数：1–100 的整数，超出的删最旧 | 20 |
| `core.health.auto_restart` | `core.health` 下 | 判定假死后是否自动重启核心（布尔）。false = 只抓证据 + 托盘提示，需手动重启 | true |
| `core.health.auto_restart_cooldown_ms` | `core.health` 下 | 自动重启冷却窗（毫秒）：60000–3600000 的整数。窗内第二次假死不再自动重启（防重启循环），只抓证据 + 提示 | 600000 |
| `core.debug_hooks` | `core` 下 | 故障注入钩子开关（布尔）。设为 true 时才允许 `debug.stall` 让 Rust 业务进程模拟无响应（复现假死现场用）。**生产不要打开** | false |
| `browser` | 顶层 | 浏览器工具的配置块（整块都可以不写） | 用下表里的缺省值 |
| `browser.screenshot.quality` | `browser.screenshot` 下（完整键名 `browser.screenshot.quality`） | 「看页面」浮窗截图的 JPEG 质量，**合法范围 1–100**（JPEG/Playwright 平台硬限）。缺省 60 是 change 实测取值：真实结果页 q30/q60/q90 = 48.8KB/84.4KB/206.7KB（1280x720），60 在清晰度与每秒轮询的体积之间取中。缺失/越界回落 60 并留一行日志 | 60 |
| `browser.screenshot.max_width` | `browser.screenshot` 下（完整键名 `browser.screenshot.max_width`） | 「看页面」截图的降采样**宽上限**（像素），只缩不放。合法值 = 正整数（≥1）；大于视口宽时等于不降采样。缺省 1280 = Playwright 新建 context 的默认视口宽（实测 1280x720），所以缺省不产生重编码损失。缺失/非正整数回落 1280 并留一行日志 | 1280 |
| `browser.screenshot.interval_ms` | `browser.screenshot` 下（完整键名 `browser.screenshot.interval_ms`） | 「看页面」浮窗的轮询间隔（毫秒），**合法值 ≥250**（约 4 帧/秒的预览下限，再低就是无意义地锤本地 RPC）。缺省 1000 = 1 帧/秒。缺失/越界回落 1000 并留一行日志 | 1000 |
| `search` | 顶层 | 搜索服务配置（整块都可以不写） | 不注册任何搜索服务，也就没有 `web_search` 工具 |
| `zhipuai` / `kimi` / `searxng` | 每个搜索服务 | 三家搜索服务的名字，对应各自的键 | 该服务不启用 |
| `deepseek` | `search` 下 | DeepSeek 自己的搜索：**不用另外买搜索 key**，复用你在 `providers` 里已经填的那把（前提是那个地址指向 `api.deepseek.com`） | 该服务不启用（写一个空的 `{}` 就算启用） |
| `search_engine` | `zhipuai` | 用哪个搜索引擎档位 | 由服务端默认决定 |
| `api_key` / `base_url` / `model` | `deepseek` 下 | 单独给搜索指定密钥、地址、模型（都可选） | 用 `providers` 里那把密钥与地址；模型用 `deepseek-v4-flash` |
| `base_url`（`searxng` 下） | `searxng` | 自建搜索服务地址 | `http://localhost:8888` |

> **`core` 块的降级边界**：旧版本不认识 `core` 块，用旧版本保存一次配置会**丢掉它**（退回默认 16705）——与 `profile` 块同一条降级边界。要回退版本前先备份 `%USERPROFILE%\.aliasagent\config.json`。

> 关于搜索：**`web_search` 工具只有在至少配了一家搜索服务时才会出现**。目前这一版里 `searxng` 在启动时被直接标记为不可用，所以实际能生效的是 `deepseek`、`zhipuai` 和 `kimi` 三家（前一家不用另外买 key，后两家要付费 key）。详见 [联网工具](tools-web.md)。

> 关于"把会话改到已有模板"：用当前会话工具栏（`对话视图` / `真实上下文` 同一行）右侧的模板下拉框，见 [Agent 模板](agent-templates.md)。切换会替换该会话运行中的 Agent 实例，并把数据库 `sessions.agent_type` 更新成新模板名；重启应用后仍按这个值重建实例。改 `agent_types` 里的模板定义本身不会改任何会话的引用。

> 关于 `deepseek` 的一条安全规矩：**只有地址确实指向 DeepSeek（含 `api.deepseek.com`）时才会复用 `providers` 里那把密钥**；地址指向别处时这个后端直接不可用、一个请求都不发（那把密钥可能是别家的，不能发到别的地址上）。

## 头像与用户资料（`avatar_path` / `profile`）

- **模板头像**：写在 `agent_types.<模板名>.avatar_path`，值是附件目录（`~/.aliasagent/attachments/`）里一张图片的**绝对路径**。上传入口在 web 模板页（`模板` → 编辑 → 选择图片）；上传走产品的附件接口，图片不复制、不建第二个目录。
- **用户资料块**：顶层 `profile` 里有两个键 —— `avatar_path`（用户头像，规则同模板头像）与 `user_id`（用户标识，用作默认身份图案的哈希种子）。两个键都可选；块里一项都没有时整块不写回。
- **不写会怎样**：没有头像就画**身份图案**（由实体 id 决定：成员用成员 id、单聊用会话 id、模板用模板名、用户用 `user_id`，缺省是产品常量 `local-user`）。同一 id 永远同一张图案，改名不改图案。头像文件被删 / 移走时同样回落身份图案，不弹错、不阻断消息渲染。
- **写回时机**：在模板页保存模板、在侧栏点「换头像 / 恢复默认」时写回；两者都写整份配置（providers / agent_types / search / spill / tool 原样保留）。`config.get` 会多返回一个 `profile` 块（含**读取期派生**的实际生效种子，界面据此画图案；这个派生值不会写进文件）。
- **手写规则**：路径里用**双反斜杠**（JSON 转义）或正斜杠；文件必须真实存在于附件目录内，且必须是文件而不是目录 —— 写错时保存会被拒绝并点名路径。`user_id` 写空串等同没写（读取侧把空串当"没有值"并留一行日志）。
- **降级边界（重要）**：**旧版本不认识这两个键**（模板的 `avatar_path` 与顶层 `profile`），用旧版本保存一次模板或配置会把它们丢掉。要退回旧版本之前，先备份 `~/.aliasagent/config.json`。

## 浏览器按需截图（`browser.screenshot`）

「看页面」浮窗每拉一帧都按这三个键执行。三个键都可省略；缺失 / 非整数 / 越界一律回落缺省并留一行日志（回落可见，不拒绝启动）。核心在启动时读一次配置，**改完要重启核心/应用才生效**。

| 键（完整名） | 默认值 | 合法范围 | 出处 |
|---|---|---|---|
| `browser.screenshot.quality` | 60 | 1–100 的整数 | 1–100 是 JPEG/Playwright 平台硬限；缺省 60 是本 change 实测取舍（真实结果页 q30/q60/q90 = 48.8KB/84.4KB/206.7KB，1280x720） |
| `browser.screenshot.max_width` | 1280 | 正整数（≥1；大于视口宽 = 不降采样） | 1280 = Playwright 新建 context 的默认视口宽（实测 1280x720），缺省不产生重编码损失 |
| `browser.screenshot.interval_ms` | 1000 | ≥250 的整数 | 250ms ≈ 4 帧/秒，是预览级刷新下限（再低就是无意义地锤本地 RPC）；1000ms = 1 帧/秒 |

可照抄（放在 `config.json` 顶层，与 `core` / `tool` 同级）：

```json
{
  "browser": {
    "screenshot": {
      "quality": 60,
      "max_width": 1280,
      "interval_ms": 1000
    }
  }
}
```

- 浮窗只截**视口**（`full_page=False`）：折叠线以下不截，也不是全页高清；要全文让模型读页面文字。
- 降采样只在图宽超过 `max_width` 时发生（用 Pillow —— 它已经是 `scripts/requirements.txt` 里 crawl4ai 的硬依赖，不是新依赖）。万一缺 Pillow，会退回全宽图并在日志与浏览器观测记录里写明，不静默违反上限。
- 这三个键会随任何一次「保存配置」整份写回（同 `spill` / `tool` / `core`）。**降级边界**：旧版本不认识 `browser` 块，用旧版本保存一次配置会丢掉它；回退旧版本前先备份 `~/.aliasagent/config.json`。

## 外部 MCP 服务器（`mcp` 块）

顶层可选 `mcp` 块：把外部 **MCP 服务端**接进来，让模型调用它们的工具（用法与限制见
[MCP 服务器](mcp.md)）。整块都可以不写 —— 不写时行为与没有这个功能时一致。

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
      },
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

| 键 | 在哪一层 | 含义 | 不写会怎样 |
|---|---|---|---|
| `mcp` | 顶层 | 外部 MCP 服务器块（整块可省） | 没有 MCP：不连接、不产生进程、工具清单不变 |
| `servers` | `mcp` | 服务器表；键是服务器名，只允许字母、数字、`_`、`-`，1..32 字符 | 空表 = 没有服务器 |
| `command` | 每个 stdio 服务器 | 可执行文件（Windows 的 `.cmd` / `.bat` 经 shell 解析） | 与 `url` 二选一，必须给一个 |
| `args` | 每个 stdio 服务器 | 命令行参数（字符串数组） | 空数组 |
| `env` | 每个 stdio 服务器 | 额外环境变量（字符串映射），合并在清洗过的父环境之上 | 空映射 |
| `cwd` | 每个 stdio 服务器 | 子进程工作目录 | 应用当前目录 |
| `url` | 每个 HTTP 服务器 | Streamable HTTP 单端点地址 | 与 `command` 二选一，必须给一个 |
| `headers` | 每个 HTTP 服务器 | 自定义请求头（字符串映射） | 空映射 |
| `enabled` | 每个服务器 | false = 保留配置但不连接（`mcp.status` 里显示 disabled） | true |
| `connect_timeout_ms` | `mcp` | 连接 / 版本协商 / 工具发现超时（毫秒） | `60000`；范围 `1000..600000` |
| `tool_call_timeout_ms` | `mcp` | 单次工具调用总时限（毫秒） | 缺省不设总时限，显式值须为至少 1000 的整数，客户端和计时器均须能无损表示。用 `mcp.status` 查看生效值和提醒 |
| `shutdown_timeout_ms` | `mcp` | 关闭时等子进程自行退出的上限（毫秒），超时后强杀进程树 | `5000`；范围 `100..60000` |

- **传输由字段推断**：同一个服务器项里 `command` 与 `url` **只能给一个**；两个都给或都不给
  时该项被拒绝，日志点名服务器与原因，**其它服务器照常连接**（局部失效不拖垮整块）。
- 超时写成非整数或越界时**回落到默认值并留一行日志**（不拒绝启动）。
- **降级边界（重要）**：**旧版本不认识 `mcp` 块**，用旧版本保存一次配置会把它整个丢掉。
  升级或降级之前先备份 `%USERPROFILE%\.aliasagent\config.json`。
- 手改这个块要**重启应用/核心**才生效；应用内"保存配置"不会丢它。

## 核心健康监控（`core.health` / `core.debug_hooks`）

核心每 `core.health.heartbeat_interval_ms` 写一次心跳文件 `~/.aliasagent/core.heartbeat`；桌面壳在核心就绪后同时看两路信号（WS `core.ping` + 心跳文件的新鲜度），**只有两路同时异常**才判定「假死」，随后先抓现场（事件包）再限频自动恢复。判定与恢复的用户视角见 [常见现象与排查](troubleshooting.md) 的「核心假死 / 无响应」。

| 键 | 默认值 | 合法值 | 出处 / 说明 |
|---|---|---|---|
| `core.health.ping_interval_ms` | 5000 | 正整数（毫秒） | 探测间隔；spec 只给了缺省值，不发明上界 |
| `core.health.ping_timeout_ms` | 3000 | 正整数（毫秒） | 单次探测超时；同上 |
| `core.health.ping_failures` | 3 | 1–10 的整数 | 连续失败阈值（spec「健康监控配置键」） |
| `core.health.heartbeat_interval_ms` | 5000 | 1000–60000 的整数 | 心跳周期；停更阈值 = 3 × 它（派生值） |
| `core.health.model_stall_ms` | 60000 | 5000–600000 的整数 | 模型流停滞归因阈值；SSE 正常 token 间隔远小于它 |
| `core.health.incident_keep` | 20 | 1–100 的整数 | 事件包保留份数（轮转删最旧） |
| `core.health.auto_restart` | true | 布尔 | false = 只抓证据 + 托盘提示（转手动重启） |
| `core.health.auto_restart_cooldown_ms` | 600000 | 60000–3600000 的整数 | 冷却窗内第二次假死不再自动重启（防循环） |
| `core.debug_hooks` | false | 布尔 | 打开后才允许 `debug.stall` 模拟无响应；**生产不要打开** |

- 缺块 / 缺键 / 值非法都**回落默认并留一行日志**（回落可见、不拒绝启动）。
- **改完要重启壳**：壳在启动时读一次这些阈值（与 `tool` 块的 `parallel_max` 同口径）。
- 桌面壳检测到假死后，按进程归属尝试保存 Rust 业务进程的 MiniDump、壳侧快照和判定记录。退出超时另存进程和转储证据，路径见 [排查手册](troubleshooting.md)。
- `core.debug_hooks` 仅用于故障演练。打开后能访问本机核心的进程可以通过 `debug.stall` 模拟无响应。日常使用请保持 `false`。

## 出错时会看到什么

| 现象 | 什么时候出现 | 怎么办 |
|---|---|---|
| 对话框里红字 `Please enter an API key` | 两步向导的第 1 步里 `API Key` 空着就点 `下一步` | 填 key |
| 对话框里红字 `请填写 Provider 名称` / `Provider "<名字>" 已存在` | 第 1 步的名字空着，或与配置里已有的 Provider 重名 | 换一个没被占用的名字 |
| 对话框里红字 `网关地址必须是以 http:// 或 https:// 开头的绝对地址` | 第 1 步的网关地址不是绝对 http(s) 地址（例如漏了 `https://`，或写了 `ftp://`） | 补成完整地址，例如 `http://127.0.0.1:3425` |
| 对话框里红字 `探测失败：<原因>。首启要求网关可达并返回模型目录：先起网关，或到 Providers 页探测后重开向导` | 第 2 步的探测没通（网关没起、地址/密钥不对、HTTP 非 200） | 先起网关并确认地址与密钥；修好后点 `上一步` 再 `下一步` 重试 |
| 对话框里红字 `探测成功但目录为空：这个网关没有返回任何模型，无法确定模型名与上下文窗口` | 探测通了但 `GET /v1/models` 返回空目录 | 去网关侧确认模型已注册；目录为空时无法确定模型名与窗口，向导不会写出配置 |
| 整屏 `Configuration Error`，下面一行 `Invalid JSON in <路径>: ...` | 配置文件不是合法 JSON（少逗号、多逗号、引号没配对） | 按提示的路径打开文件修好，重启应用 |
| 整屏 `Configuration Error`，下面一行 `Unexpected data structure in <路径>: ...` | JSON 合法但结构不对（例如某个供应商少了 `api_key`，或 `agent_types` 里少了 `general`） | 按上面的完整示例补全 |
| 又弹一次欢迎对话框 | 配置文件不存在（这是**唯一**的自动入口）。缺 `max_context_tokens` **不会**再弹它——那是合法状态 | 按对话框填；已有配置只是缺窗口的话，去 「设置 → 模板配置」写覆盖值或先在 「设置 → Provider 配置」探测目录 |
| 界面顶部红条 `Agent 模板 "<名字>" 的上下文窗口无法确定：...两条出路：① 去 Providers 页探测 provider "<名字>" 的目录；② 在 agent_types.<名字>.max_context_tokens 写一个正整数覆盖。` | 该模板的模型在 Provider 目录里没有正数 `context_window`，配置里也没有正整数覆盖值 | 二选一：到 「设置 → Provider 配置」探测这个 Provider（推荐，此后窗口跟随目录）；或在 `config.json` 的该模板下写一个正整数 `max_context_tokens`。修好前这个模板不能创建实例，也不会按 0 继续发送全文 |
| 界面顶部红条 `Agent 模板 "<名字>" 不存在：拒绝创建实例，也不会退回 general` | 会话保存的模板名在 `agent_types` 里找不到 | 用 「设置 → 模板配置」添加一个同名模板，或用当前会话工具栏的模板下拉把它换到一个已存在的模板（切换后数据库 `sessions.agent_type` 会更新；本版没有改名入口） |
| 界面顶部红条 `未知工具：<名字>（模板 "<名字>"）：不在 ToolCatalog 中。不会静默丢弃...` | 模板的 `tools` 里写了工具目录中不存在的名字 | 用 「设置 → 模板配置」改工具集合；不会静默删掉这个名字继续跑 |
| 日志里多一行 `compaction_threshold_percent=... is absent or not an integer in 1..100 — using the default 25% ...` | 这个键写了小数、`0`、负数、大于 `100`、或者写成了字符串 | 改成 1 到 100 的整数；不改也能用（按 25% 走） |
| 日志里多一行 `compaction_wait_threshold_percent=... is absent or not an integer in 1..100 — using the default 75% ...` | `compaction_wait_threshold_percent` 写了小数、`0`、负数、大于 `100`、或者写成了字符串 | 改成 1 到 100 的整数；不改也能用（按 75% 走） |

日志在 `%USERPROFILE%\.aliasagent\logs\sidecar.log`。

## 图片上限（不是配置项）

贴进输入框的图片有两条**代码里固定的**规矩，它们**不是** `config.json` 的键（改不了）：

- **单张上限为 33554432 字节（32 MiB）**。参见 `Docs/DeepSeekAPIDoc.md` §6.4.3「单张图片最大大小」。
  超限的图片在上传时就被拒绝并显示原因（不截断、不静默丢图）。
- **类型判定看文件头魔数**（PNG / JPEG / GIF / WebP），扩展名与声明的 MIME 都不作数。

一次请求里的图片总预算（单张字节、单边像素、一次请求图片数、base64 负载总量）沿用
发送期既有规则：超预算的那一张会被换成**可见**的省略说明，其余照发。怎么在 web 端贴图、
会看到哪些提示，见 [web 管理屏](web-management.md)。

## web 客户端（构建期参数）

web 聊天屏的重连/心跳/贴底参数不是 `config.json` 里的键，而是**构建 web 客户端时**的
Vite 环境变量（`VITE_BOTTOM_THRESHOLD_PX`、`VITE_RECONNECT_BASE_MS`、
`VITE_RECONNECT_CAP_MS`、`VITE_HEARTBEAT_PERIOD_MS`、`VITE_HEARTBEAT_TIMEOUT_MS`）。
默认值、单位与配错时的行为见
[无头核心与 web 客户端](web-core-shim.md#完整聊天屏参数) 的「完整聊天屏参数」表
（那份表与 `web/src/tokens.ts` 由文档守卫绑定，这里不复制数值以免两处漂移）。

## 限制

- **搜索、spill 改完要重启应用**：配置只在启动时读一次，运行中改这些段不生效（Provider 例外：用 「设置 → Provider 配置」改完立即写回，之后创建或恢复的实例就用新值）。
- **Agent 模板用 「设置 → 模板配置」改，不用重启**：保存只影响**之后创建或恢复**的实例；已经运行的会话继续使用创建时的配置。要让当前会话立刻用上新模板，用工具栏的模板下拉显式切换（它会替换运行实例并更新数据库 `sessions.agent_type`）；只在会话列表里重新选中它不会重建实例。
- **模板没有删除入口、也不能改名**：模板名是会话的持久化引用键，创建后只读；本版只支持添加与修改。
- **Provider 用 「设置 → Provider 配置」改，不重启生效**：新增 / 编辑 / 改名 / 删除与"探测"都在「设置 → Provider 配置」里；密钥框是遮蔽输入，列表不显示明文。也可以继续手改文件里的 `api_key`、`base_url`，那种方式仍需重启。
- **`spawn_subagent` 不会自动加到既有模板**：新首启配置包含它；旧十项清单与"用户主动删除"形状相同，迁移不会替你加回，需要时在 「设置 → 模板配置」里显式勾选（见 [子 Agent](agent-subagents.md)）。
## 成员 / 会话覆盖层（不是 config.json 键）

一个 Agent 实例的生效配置 = **模板 + 覆盖层**。覆盖层只做「收紧」与「追加」，v1 只有
三个字段（camelCase，不是配置文件里的键）：

| 字段 | 含义 | 取值与空值三态 |
| --- | --- | --- |
| `toolsSubset` | 工具子集：只能在模板已有工具上收紧，生效 = 模板工具 ∩ 子集（顺序按模板） | 字段缺席 = 无覆盖（用模板全集）；显式 `[]` = **零工具**；写模板没有的工具 ⇒ 保存被拒并列名字 |
| `systemPromptAppend` | 系统提示词**追加**（append，不替换模板提示词） | 缺席 = 不追加；空串 = 追加内容为空（不多出空行） |
| `thinkingEffort` | 思考强度 | 白名单 「low」 / 「medium」 / 「high」 / 「xhigh」 / 「max」；显式空串 = **关闭思考**；非白名单 ⇒ 保存被拒并列出合法档位 |

三个字段的**空值三态互不等价**：字段缺席 / 显式 `[]` / 显式空串 是三件不同的事
（见上表）。这也是为什么不能用「有没有值」来推断「有没有覆盖」。

**它们存在哪里**：成员行的 「overrides_json」 列，或单 agent 会话行的 「overrides_json」 列
（同一个解析器、同一份格式）。**不是 `config.json` 键**：不改模板、不改
`agent_types.<模板名>`，也不给 `config.json` 增加任何键；模板仍是预设，覆盖层叠在它上面。

**生效时机**（与模板的非推理字段同口径）：

- 工具子集与提示词追加在**实例创建 / 恢复时**生效；运行中的实例不会逐轮热替换它们。
- `thinkingEffort` 沿用既有热更新口径：**下一条消息**生效。
- 编辑成员覆盖层（`group.member.update`）会**重建实例**，使新的工具清单与提示词在下一轮
  立即生效；模型与上下文窗口保持模板级冻结，覆盖层不能改它们。
- 单 agent 会话与群成员走**同一条**解析路径。

## 组的运行设置（不是 config.json 键）

群聊（组会话）有两个**按组**保存的运行设置。它们存在 `sessions` 表的两列里，**不是**
`config.json` 键 —— 配置文件的任何段里都不该出现这两个名字：

| 设置 | 存储列 | JSON 字段 | 取值 | 默认 |
| --- | --- | --- | --- | --- |
| 自发反应开关 | `reactions_enabled` | `reactionsEnabled` | 布尔（1 = 开，0 = 关） | 新建组**开**；从 v9 升级上来的旧组**关**（保留旧点名体验，可在组视图打开） |
| 反应轮数上限 | `max_reaction_rounds` | `maxRounds` | 整数 1..100，或 NULL | NULL = 产品默认 **100** |

- 上限是**每组**设置，只计反应轮，而且是**每条用户触发一份预算**：用户新发一条消息把
  `rounds` 重置为 0，agent 自己的公开回复不重置；被点名（`speaker` / `@提及`）的定向轮
  不计数、不被拦截。预算耗尽且没有排队的用户请求时链以 `stopReason = round_cap` 优雅停止
  （不是报错）。
- 从群资料打开「回复设置」，展开「反应轮数」后修改，点击「保存轮数」或按回车提交。失焦不会保存，留空后保存可恢复默认 100。
- 改这两个设置走 `group.update`（`reactionsEnabled` / `maxRounds`；`maxRounds` 显式「null」
  = 恢复默认，字段缺席 = 不改）；反应链运行中返回可归因 busy，不排队。
- 默认上限为 100，取值范围为 1–100。每个群的设置保存在会话数据中，`config.json` 不提供全局覆盖项。

### Antigravity CLI

在 `providers` 中合并一个独立条目，例如 `"agy-work": {"kind":"antigravity","startup_timeout_ms":60000,"shutdown_timeout_ms":5000}`。启动和关闭超时单位为毫秒。可选的 `command` 填主机上 agy.exe 的绝对路径，包含空格也不用额外加引号，不附带参数。留空时依次查 PATH、`%LOCALAPPDATA%\agy\bin\agy.exe`。指定路径无法运行时请修正该项。使用 CLI 本机登录，无须填写网关密钥。手机端沿用主机已信任的命令。
