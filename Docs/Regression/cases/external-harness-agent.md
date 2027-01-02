# external-harness-agent

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-4a3a18e32a131be8.23e433ea8cb43109 按目标选择执行协议和人格

**Codex provider 与适配器边界** · 主规格

- **WHEN** 加载一个指向已登记或内置目标的模板
- **THEN** `providers.<名字>.kind` SHALL 是可选字符串：缺席、空串或 `null` 时该 provider 是 **HTTP provider**，其 `api_key` / `base_url` / 目录探测与既有行为 MUST 逐字不变；`kind = "codex"` 时该 provider 是**外部 Codex harness provider**；`kind = "antigravity"` 使用官方 Antigravity CLI 的 ACP 路径；其它非空 `kind` 值 SHALL 被可归因拒绝并列出当前支持的类型，MUST NOT 被静默当作 HTTP provider。**模板侧零新字段**：`agent_types.<名字>.provider` SHALL 引用已配置的 provider 或内置执行方式 `@local/codex`、`@local/antigravity`。选择任一本地目标时 SHALL 复用 CLI 自动发现，允许 `model` 为空并在创建线程、恢复和发送时省略模型覆盖。模型探测与模板保存 SHALL 保持 `providers` 中的用户条目不变；对 Codex，模板的 `model` SHALL 作为 Codex 的模型选择，`thinking_effort` SHALL 作为 Codex 的 effort（档位集合遵守 Codex 模型规范，见 `provider-model-discovery`；MUST NOT 再套本产品五档白名单），`system_prompt` SHALL 作为人格，`avatar_path` SHALL 只影响界面。

### S-5fa10597fe3b9d64.3e07c83b857e39ef Codex 模板桥接与配置兼容

**Codex provider 与适配器边界** · 主规格

- **WHEN** 载入 Codex 配置并创建实例
- **THEN** Codex provider 下模板的 `tools` 与内置成员**同语义**（2026-12-05 用户裁定）：勾选的工具经下方 MCP 桥真实暴露给外部进程，未勾选的不暴露；`input_modalities` / `max_context_tokens` / `compaction_threshold_percent` / `compaction_wait_threshold_percent` MUST NOT 影响执行（这些是内置管线概念，由外部 harness 自管上下文）；这些不适用的键若存在 SHALL 原样保留在配置中，并在实例创建时打一行日志点名「对 Codex provider 不适用」，MUST NOT 静默删除用户配置。Codex provider 的 `api_key` / `base_url` MUST NOT 被要求；`kind` 的合法性 SHALL 在 provider 保存 / 候选预检 / 实例创建三处一致校验；`AppConfig` 解析 MUST NOT 因未知 `kind` 让应用启动失败。

### S-486395a89c3f0348.511095bf4bb74668 Codex 发现与超时生效

**Codex provider 与适配器边界** · 主规格

- **WHEN** 解析 Codex 运行器的命令和超时选项
- **THEN** Codex provider 的进程发现与超时 SHALL 是 **provider 条目字段**：`providers.<名字>.command`（字符串；显式配置优先，缺省/`codex` 走自动发现链：PATH → MSIX 商店包（`Get-AppxPackage -Name OpenAI.Codex` 或 `C:\Program Files\WindowsApps\OpenAI.Codex_*` 前缀匹配 → `<InstallLocation>\app\resources\codex.exe`，**每次启动现解析，MUST NOT 写死版本路径**）→ npm 全局 → 版本管理器 shim（volta / fnm / scoop）；每个候选 SHALL 跑 `--version` 验证可用才采纳，全部落空 SHALL 给可归因错误并列出该 provider 名、试过的位置与结果）、`startup_timeout_ms`（整数，缺省 60000，范围 1000..600000）、`shutdown_timeout_ms`（整数，缺省 5000，范围 100..60000）。后两者的缺省与范围**复用** MCP 连接/关闭超时常量（`rust/core-host/src/native/store/config.rs` / `rust/core-host/src/native/mcp.rs`），不另编数字。配置结构不拒绝多个 Codex provider 条目，但语义按单个 Codex provider 走（见 `agent-config` 的 Provider definition）；每个条目的 `command` 各自解析；非法值 SHALL 回落缺省并逐键打一行日志；三键 SHALL 写回该 provider 的配置并登记进 `Docs/user-guide/configuration.md` 的键表。进程启动 SHALL 允许使用 `-c, --config <key=value>`（本机 help 已核实 app-server 接受 dotted path）作为备选注入面。

### S-2a56a86cf3c350c0.4849c23bfc57c86c 旧 HTTP provider 无 kind 逐字不变

**Codex provider 与适配器边界** · 主规格

- **WHEN** 一份既有配置的所有 provider 都没有 `kind` 键
- **THEN** 全部 provider 按 HTTP 加载，`api_key` / `base_url` / 目录探测与行为与本能力引入前逐字一致，`toJson` 不新增 `kind` 键

### S-cbcc4eca255a5bf3.843482d17883cf57 Codex provider 不需要 api_key/base_url

**Codex provider 与适配器边界** · 主规格

- **WHEN** 用户保存 `{"kind":"codex","command":"...","startup_timeout_ms":60000}` 的 provider，没有 `api_key` / `base_url`
- **THEN** provider 保存成功；配置里该条目没有 `api_key` / `base_url`，`kind` / `command` / 超时原样写回；引用它的模板才需要提供 `provider`

### S-50dfd2f16816daea.524940e51fd48b87 模板引用 Codex provider 时 provider 仍必填

**Codex provider 与适配器边界** · 主规格

- **WHEN** 用户保存一个 `model` 非空、`provider` 为空或未提供的模板
- **THEN** 模板保存/创建被拒绝并指出 provider 必填；MUST NOT 因为系统里存在 Codex provider 就允许模板省略 provider

### S-619fda368e8f2163.86828aed0e2e5433 未知 provider kind 可归因拒绝

**Codex provider 与适配器边界** · 主规格

- **WHEN** 用户把 provider 的 `kind` 写成 `"gemini"`（本版未实现）或 `"claude-code"`
- **THEN** provider 保存/候选预检被拒绝，错误文本点名该值并列出当前支持的类型（`codex`、`antigravity`），MUST NOT 落成 HTTP provider、MUST NOT 崩溃

### S-cddd10050a3c4b1b.d8891ef3a5a06bcf Codex provider 下不适用的模板键保留且可见

**Codex provider 与适配器边界** · 主规格

- **WHEN** 一个引用 Codex provider 的模板同时带着 `tools`、`max_context_tokens` 与压缩阈值
- **THEN** 这些键仍在配置里原样保留；创建实例时日志只点名窗口与压缩参数不适用，勾选的工具按模板进入应用桥

### S-c032751785007996.f6dd796d3287be8d provider 配置键有缺省与范围

**Codex provider 与适配器边界** · 主规格

- **WHEN** 某个 Codex provider 的 `startup_timeout_ms` 写成 0 或字符串
- **THEN** 生效值回落 60000，日志点名该 provider、键与原始值；`configuration.md` 的键表能查到该键、缺省与范围

### S-2abc2aad21a43269.b625c300dcf1984d provider 显式 command 优先

**Codex provider 与适配器边界** · 主规格

- **WHEN** 某个 Codex provider 显式写了 `command`（例如一个可用的绝对路径）
- **THEN** 发现链 MUST NOT 覆盖它；启动使用该路径，且仍以 `--version` 成功作为可用判据

### S-18e6608d244e3e52.a1c7ec48bb0f3ba2 缺省 command 走发现链并逐个验证

**Codex provider 与适配器边界** · 主规格

- **WHEN** 某个 Codex provider 没有显式 `command`（或为 `codex`），PATH 上没有 codex，但本机存在 MSIX 商店包
- **THEN** 发现链按 PATH → MSIX（`Get-AppxPackage` / `WindowsApps\OpenAI.Codex_*` → `<InstallLocation>\app\resources\codex.exe`）→ npm → 版本管理器的顺序探测；只有 `--version` 成功的候选被采纳；全部落空时错误列出该 provider 名、试过的位置与结果，MUST NOT 回落到一个未经 `--version` 验证的路径

### S-28b62e0b18fdfa26.24a79dfa69a398ef 多个 Codex 条目不被拒绝、命令互不覆盖

**Codex provider 与适配器边界** · 主规格

- **WHEN** 配置里出现两条 Codex provider，各自 `command` 指向不同路径
- **THEN** 结构不拒绝；两条 provider 各自解析/启动自己的命令，互不覆盖；一个 provider 的命令失败不影响另一个（语义按单个 Codex provider 走，此场景只钉「不拒绝、互不污染」的健壮性）

### S-a3de3e70b17f06c2.6f98deb9b818b8a0 MSIX 版本目录变化后重新解析

**Codex provider 与适配器边界** · 主规格

- **WHEN** 商店更新使 `InstallLocation` 的版本号目录变化
- **THEN** 下一次启动发现链重新解析出新路径并启动成功；实现里 MUST NOT 存在写死的旧版本路径常量

### S-76e8667978cbd44e.1db4f92b9af8f428 独立进程的通道和工作区

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** Codex App Server 启动并开始收发消息
- **THEN** 进程 SHALL 通过 stdio 交换 newline-delimited JSON、JSON-RPC 2.0（线上不带 `"jsonrpc":"2.0"` 字段），并在任何其它方法之前完成 `initialize` 请求与 `initialized` 通知。客户端 SHALL 为每个请求分配唯一 id 并正确配对响应与通知；MUST NOT 把 A 请求的响应交给 B。stdout 里的非 JSON 行 SHALL 记一行日志后继续读下一行（MUST NOT 因一行坏数据把整轮判死）；stderr 逐行进日志但 MUST NOT 被当成失败信号。进程的工作目录 SHALL 是该外部成员/会话的工作区，且同一进程的 `thread/start` SHALL 使用同一路径。

### S-5434f4c7f99086e5.da41eec946306acb 启动和销毁边界

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** 实例启动失败、被移除或产品退出
- **THEN** 进程生命周期 SHALL 由实例生命周期驱动：移除群成员、删除组、删除会话、应用停机 SHALL 关闭对应进程；关闭顺序 SHALL 是「关闭 stdin → 等待不超过 `shutdown_timeout_ms` → 强制终止进程树（Windows 上含子进程）」，MUST NOT 留下孤儿进程。关闭期间在途 turn SHALL 以可归因失败/取消结束，MUST NOT 永远挂起。启动失败（命令不存在、退出码非零、握手超时）SHALL 产生点名命令、退出码或超时、以及 stderr 尾部的可归因错误；MUST NOT 静默回落到内置执行。

### S-22ed4f5352f62a48.e4c34c337f6559d1 按安装方式启动

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** 通过本地已安装的 Codex 建立连接
- **THEN** 启动命令 SHALL 来自自动发现链或显式配置；MSIX 商店包内是原生 `codex.exe`（`<InstallLocation>\app\resources\codex.exe`），`InstallLocation` 含版本号，SHALL 每次启动现解析，MUST NOT 写死版本路径；npm 的 `.cmd` / `.bat` 包装 SHALL 用 `cmd.exe /c` 启动（参数仍按列表传，MUST NOT 拼 shell 字符串）。本机 CLI 的 `daemon`（本地 app-server 守护进程管理）与 `proxy`（stdio 桥到运行中的 control socket）形态 SHALL NOT 作为实现前提；SHALL 每成员直接起 `codex app-server` 的 stdio 子进程，是否/如何复用共享 daemon 留后续。

### S-4603ce859587aa1a.c52d5e287f93644a 一个成员一个进程

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** 一个组里有 2 个外部成员，且两者都开始过轮
- **THEN** 并行期间各有独立的 App Server 进程，各自的 cwd 与配置互不覆盖。一次执行结束后回收进程，同一成员下一轮恢复同一原生会话

### S-9e350804e4b314f1.874482a3ff28668a 握手顺序正确

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** runner 启动进程并发送第一个业务请求
- **THEN** 该请求之前已经发出 `initialize` 并收到响应、随后发出 `initialized`；未握手就发业务请求会被假服务端拒绝并被适配器报告为启动失败

### S-c8d56b6eedb11647.cc7d08dc33e77200 启动失败可归因且不回落内置

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** 某个 Codex provider 的 `command` 指向一个不存在的可执行文件
- **THEN** 该轮失败，错误文本点名该 provider、命令、原因与（若有）退出码；没有发生任何 HTTP 模型请求，也没有写公开回复

### S-48e7b8790ce5bb08.e496cfedf6c9b8f7 销毁杀进程树不留孤儿

**每成员独立 App Server 进程与生命周期** · 主规格

- **WHEN** 一个外部成员进程自己再起一个子进程，随后该成员被移除或应用停机
- **THEN** 关闭返回后两个进程都不在运行（按 pid 检查），关闭耗时不超过 `shutdown_timeout_ms` 加合理余量

### S-9c4e0a917a3b287d.a5f9c80ba64d28ab 首轮 bootstrap

**native-thread 增量上下文与 bootstrap** · 主规格

- **WHEN** 一个新加入组的外部成员第一次被触发反应
- **THEN** 该 turn 之前先执行 `thread/start` 且其 `developerInstructions` 含人格；turn 输入含群名册、当前工作区与触发消息

### S-192ef1dfc2f591aa.492e556332526700 第二轮只发增量

**native-thread 增量上下文与 bootstrap** · 主规格

- **WHEN** 同一外部成员在首轮成功后又收到一条新的用户消息与两条他人公开回复
- **THEN** 第二次 turn 的输入只含这三条新内容（带归属），MUST NOT 重发首轮已投递的历史，MUST NOT 包含该成员自己此前的回复

### S-28cce9a400476e8f.581ff3bb2497851d 他人私有行永不进入外部输入

**native-thread 增量上下文与 bootstrap** · 主规格

- **WHEN** 同组的内置成员产生了 thinking 与工具调用私有行，随后外部成员起跑
- **THEN** 发给 App Server 的 turn 文本里不含这些私有内容（正文、工具名、结果都没有），只含公开行

### S-8cef759496bbf711.aa255776ba4857d1 水位跨重启保留

**native-thread 增量上下文与 bootstrap** · 主规格

- **WHEN** 核心重启后同一个外部成员再次起跑
- **THEN** 从数据库读回 `external_thread_id` 与 `external_last_seq`，先 `thread/resume`，只投递水位之后的公开行，MUST NOT 从头重发

### S-21944620177147da.7a7a98a8c2375688 turn 失败不推进水位

**native-thread 增量上下文与 bootstrap** · 主规格

- **WHEN** 一次外部 turn 在 `turn/completed` 之前失败
- **THEN** `external_last_seq` 保持原值；下一轮会再次投递同一批增量（日志可见重复投递是预期）

### S-49a0f0fa8ca827b7.16d4a0f0500639c9 人格来自模板且不写 AGENTS.md

**人格注入与工作区纪律** · 主规格

- **WHEN** 一个引用 Codex provider 的模板的 `system_prompt` 是「你是审稿人」，该成员第一次起跑
- **THEN** 发给 App Server 的 `thread/start` 参数里 `developerInstructions` 含这段人格；工作区里没有新建或修改 `AGENTS.md`（文件不存在或逐字未变）

### S-b481be42c981153d.7f622685b6a8960f resume 重新供给人格

**人格注入与工作区纪律** · 主规格

- **WHEN** 进程重启后对同一 thread 调 `thread/resume`
- **THEN** 请求带当前模板的 `developerInstructions`（与 `thread/start` 同值，或模板重建后的新值），MUST NOT 省略该字段让 Codex 沿用旧人格

### S-c1b9cc9b44185b24.5b53fce9eb1e158c 名册变更下一轮可见

**人格注入与工作区纪律** · 主规格

- **WHEN** 组里新增成员「丁」后，外部成员「甲」再次起跑
- **THEN** 本轮情境头里的名册包含「丁」，MUST NOT 仍只列旧名册

### S-18af8b6f1188de4a.8e3b8d51d5ebfea4 模板名不进模型可见处

**人格注入与工作区纪律** · 主规格

- **WHEN** 捕获外部成员一轮实际发出的 `thread/start` / `thread/resume` 参数与 turn 文本
- **THEN** 其中不含该成员的模板名（身份只用显示名）；MUST NOT 出现「你是模板 X」这类句子

### S-8b776fecdb1b84df.191f1cddc411b040 思考与工具落私有行、最终回复公开

**Codex 事件翻译与历史落库** · 主规格

- **WHEN** 一个外部群成员一轮里产生 reasoning、一次命令执行与最终回复「结论是 A」
- **THEN** reasoning 与命令执行各落一条 `private-to-author` 行（author 为该成员），最终公开行只含「结论是 A」、`tool_calls` 与 `thinking_json` 为 NULL

### S-8a3268ffc4671520.ec21141598dcff2d 事件增量回调可见

**Codex 事件翻译与历史落库** · 主规格

- **WHEN** App Server 流式发出 agent message 的多个 delta
- **THEN** 界面收到对应的流式文本回调（`onChunk`），最终消息只落库一次

### S-e8a94de295e76cc3.ae4897fac46ff5bb usage 映射计量

**Codex 事件翻译与历史落库** · 主规格

- **WHEN** `turn/completed` 带 `input_tokens` / `output_tokens`
- **THEN** 该轮计量记录累加这两个数并计一次请求；缺失字段时对应值为 0 且日志有一行点名缺失

### S-2998635314d498d0.7761946c88ab5cbd 未知 item 类型可见

**Codex 事件翻译与历史落库** · 主规格

- **WHEN** App Server 发来一个适配器不认识的 `item/completed` 类型
- **THEN** 库里出现一条私有文本行点名该类型，日志只打一次；该轮继续完成，MUST NOT 崩

### S-7f3fa6e4613ac328.9738f96c1587645c 失败不写成功行

**Codex 事件翻译与历史落库** · 主规格

- **WHEN** 一轮以 `turn/failed` 结束
- **THEN** 该轮结果为 failed、错误文本含 turn id 与原因；没有公开回复行，链步骤按既有失败口径记录

### S-f72d0611b70c5905.be235b80c56c1f58 外部工作区来源

**零审批全权限与工作目录** · 主规格

- **WHEN** 单聊或群成员准备执行
- **THEN** 外部成员的工作目录 SHALL 等于会话/组的工作区（单聊取 `sessions.workspace`，群成员取组的共享工作区；NULL 时用产品既有缺省 `ConfigService.homeDir`），成员 MUST NOT 有私有工作区。若外部 harness 要求工作目录是 Git 仓库且没有可用的关闭配置，启动/该轮 SHALL 失败并给出点名工作区路径与「要求 git 仓库」的可归因错误；产品 MUST NOT 擅自在用户工作区执行 `git init`，MUST NOT 把工作区描述成沙箱。

### S-5c70f57dd867e088.7da0deb592fb0677 请求带零审批全权限

**零审批全权限与工作目录** · 主规格

- **WHEN** Codex 单聊开 thread
- **THEN** 请求里 `approvalPolicy` 为 `never`、`sandbox` 为 `danger-full-access`；执行路径上没有「等待用户确认」的分支

### S-1297ebe1caa730a9.abe4bf8bbe2a983d Codex 只对当前 AliasAgent 桥逐工具审批

**零审批全权限与工作目录** · 主规格

- **WHEN** 新建或恢复 Codex 线程，当前回环桥发布本轮工具目录
- **THEN** 系统 SHALL 只为该目录中的工具向 `mcp_servers.aliasagent.tools` 传递逐项 `approval_mode = "approve"`，空目录不附加审批配置。保留 `approvalPolicy = "never"`、原生沙箱和群工作授权。MUST NOT 将此设置扩展至服务默认策略、其他 MCP 服务或用户全局配置

### S-6a51258fff534c33.827c95c543efd5ff 工作目录是会话/组工作区

**零审批全权限与工作目录** · 主规格

- **WHEN** 群组工作区被切换到 `<目录 B>`，外部成员随后起跑
- **THEN** 该进程/thread 的 cwd 是 `<目录 B>`，MUST NOT 是成员私有目录或旧工作区

### S-8b443f156d4b0b8b.02c543879266d789 非 git 工作区失败可归因

**零审批全权限与工作目录** · 主规格

- **WHEN** 外部 harness 拒绝非 Git 工作区且没有关闭检查的配置
- **THEN** 该轮失败，错误文本点名工作区路径与实际执行目标及其 Git 要求；工作区里没有多出 `.git` 目录

### S-24e921e73e40847b.c6df1b36d19d6421 图片不静默丢

**零审批全权限与工作目录** · 主规格

- **WHEN** 用户给一个 provider 为 Codex 的单聊会话贴图并发送
- **THEN** 界面显示「图片未发送」的可见提示；实际发给外部 harness 的输入不含该图片，MUST NOT 假装发送成功

### S-42c566c01005f38c.c2950d25a5be316a 取消优先走中断 RPC

**取消、进程回收与 thread 丢失恢复** · 主规格

- **WHEN** 一个外部 turn 在途时用户取消
- **THEN** 适配器发出中断 RPC；收到 `interrupted` 后该轮以 cancelled 结束，没有公开回复行

### S-df1ad64bbd4e4727.219c2ad6e58feb0b 中断失败兜底杀进程

**取消、进程回收与 thread 丢失恢复** · 主规格

- **WHEN** 中断 RPC 超时或报错
- **THEN** 适配器终止该进程树，该轮以 cancelled 结束；后续再次起跑会重新启动进程

### S-50b7331b61b5b581.8594b8a4cb1a3599 thread 丢失后新 thread 恢复并发出不被覆写的瞬态恢复提示

**取消、进程回收与 thread 丢失恢复** · 主规格

- **WHEN** 持久化的 thread/session id 已失效，下一次 `thread/resume`（或 ACP `session/resume`）返回缺失错误
- **THEN** 系统开新会话、在首轮发请求前发出瞬态 `external.phase`（`phase="recovered"`，不被首轮 `"sending"` 覆写）、向新会话发送含恢复点声明与权限内有界近期公开对话片段的 bootstrap、把新 id 与水位置回数据库；日志点名旧 id 与失败原因，该轮正常完成而不是失败，且不泄露他人私有行、早于 `history_after_seq` 行或超出 `visibilitySeq` 的消息

### S-842ac485e1c180c3.09b70758dc31badd 恢复不伪造历史

**取消、进程回收与 thread 丢失恢复** · 主规格

- **WHEN** thread 丢失后恢复并再次提问
- **THEN** bootstrap/文档明确说明更早的 native 历史不在新 thread 里且不可恢复、所附片段仅为近期可见公开对话；MUST NOT 声称「已恢复全部历史」

### S-d2e36539acaf19eb.7370d15cc5826b0f 工具调用按令牌归属成员

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部成员「甲」的进程调用 `group_react {pass:false, message:"我补充一点"}`
- **THEN** MCP server 用令牌解析出 `(groupId, 甲)`，在本轮记录该决定；`group.chain` 该步为 `replied`，公开行作者是「甲」

### S-a8ef4c5e76fc09b4.2f4405f6d2550995 未知令牌被拒

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 一个带随机 token 的请求调用 `group_react`
- **THEN** 返回 MCP 错误；没有任何群状态变化、没有消息行；日志不包含该 token

### S-a53c94281d6621f5.7dbfbd7c2de289c5 PASS 不写公开行

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部成员调用 `group_react {pass:true, message:"我这轮不发言"}`
- **THEN** 不写公开行、不发公开事件，该步为 `passed`；MUST NOT 出现任何「我 PASS」文本

### S-8f7582df59efee16.16edaef0d1915f1f 非法 group_react 经 MCP 纠正

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部成员连续 3 次调用非法 `group_react`（如 `pass=false` 缺 `message`），第 4 次合法
- **THEN** 前三次各回一行 isError 并各用一次纠正机会，第四次合法调用正常闩锁收尾

### S-c2af8617db079154.e9c830df0dffa6f2 turn 结束未交卷收到提醒 turn

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部成员一个 turn 完成但没有任何合法 `group_react` 交卷，且答复义务仍未完成
- **THEN** 在预算内追加输入恰为「请以 group_react 收尾。」的私有提醒 turn；耗尽则停在可重试的步骤结果

### S-3a5133151dbc487b.d3caf1f3b1cb9a51 合法交卷后再调被忽略

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部成员合法调用 `group_react {pass:false, message:"A"}` 后，同一 turn 又调用 `group_react {pass:false, message:"B"}`
- **THEN** 以首个合法调用为准（公开行为「A」）；第二次调用回 `isError`「本轮已交卷，后续调用被忽略。」

### S-adbc3ff70c96f340.63dec0bc69bd1017 单聊注入应用工具、无交卷工具

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 一个 provider 为 Codex 的单聊会话起跑，其模板勾选了 browser 四件套，且当前执行已获授权
- **THEN** 它的进程配置里注入 MCP server，`tools/list` 含四个 browser 工具、不含 `group_react` / `group_route`；调用 `browser_navigate` 经桥在 sidecar 执行并原样返回页面文字

### S-650ddf6303987cdf.cc782f2244e97c3a 群主轮的 group_route 交卷

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部成员被设为群主并触发群主合并轮，它经桥调用 `group_route {pass:false, message:"先让甲说", members:["甲"]}`
- **THEN** 桥闩锁该路由决定，`group.chain` 记录与内置群主同形状的路由结果，「甲」按波次起跑；该轮若调用 `group_react` 则回 `isError` 一行点名本轮该用 `group_route`

### S-ea76ab721ef1bcf2.eeb7915c8928ecbc 未勾选工具与失效绑定不暴露，已勾选待认领工具按服务端硬鉴权

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 外部群成员模板勾选了 `read_file` 与 `write_file`、未勾选 `run_command`，且当前尚未认领工单，客户端请求 `tools/list` 后依次尝试在认领前调用 `write_file`、调用 `group_work(claim)`、不重拉 `tools/list` 直接调用 `write_file`、以及调用 `group_work(release)` 后再次调用 `write_file`
- **THEN** `tools/list` 包含 `read_file` 与带 `【需先通过 group_work(claim) 认领工单授权】` 描述前缀的 `write_file`，不含未勾选的 `run_command` 与非群主 `group_route`；认领前调用 `write_file` 返回 `execution_permission_required`；调用 `group_work(claim)` 后无需重拉 `tools/list` 即可在同一轮直接执行 `write_file`；`release` 后再次调用 `write_file` 返回 `execution_permission_required`；若模板随后撤销某工具或 MCP 绑定失效，该工具立即从 `tools/list` 消失且调用被拒

### S-90127b7736756c49.8162cd6cca58d0e4 工作授权变化时保持一致

**作为 MCP server 的通用工具桥** · 主规格

- **WHEN** 同一外部成员认领后结束本次执行，跨轮续做时工具桥刷新，旧调用在撤权或执行句柄被外部替换后到达
- **THEN** 无需重新认领，按本次执行身份与现行权限重算授权，撤权或替换句柄后的旧调用均不得执行；无法实施等价限制时明确拒绝相关操作，不更换账号或放开权限

### S-e73ad56818a21b02.8b37b84c3759310e 日志能串起一轮

**可观察性与可归因** · 主规格

- **WHEN** 一个外部成员完成一轮
- **THEN** 日志里能按成员标识找到「进程启动 / 握手 / thread / turn 开始 / turn 完成」这几行，且这些行不含令牌或密钥

### S-325cfbe751331daf.46fdd3aa40fab86e 失败在链里可归因

**可观察性与可归因** · 主规格

- **WHEN** 外部成员一轮失败（进程崩溃或 turn failed）
- **THEN** `group.chain` 对应步骤 `status=failed` 且 `error` 非空点名原因；MUST NOT 只有 `failed` 而没有原因

### S-873ab8142a4d82b6.d3f4afc3af64d872 首次启动与已有 turn

**启动与执行各阶段的取消必须释放本轮** · 主规格

- **WHEN** 在进程启动、thread 创建、turn 建立和工具执行中分别请求取消
- **THEN** 各自都能结束；同一会话下一条正常消息可执行，迟到事件不能生成旧轮正文或结束新轮

### S-bda47a5bb09493ed.52b87bb7d6a580ef 参数不同的同名工具

**外部调用的开始参数贯穿完成和历史** · 主规格

- **WHEN** Codex 先读 note.txt 再读 result.txt
- **THEN** 实时、刷新后及持久记录能分别核对两个路径，真正无参数的工具显示无参数

### S-8423fa1d03294339.dc25720f815b7946 先当普通成员再升任

**已启动 Codex 成员换任后的工具目录与角色一致** · 主规格

- **WHEN** Codex 作为普通成员已在同一线程发过言，群空闲后用户将其设为群主并立即发送下一条任务
- **THEN** 新群主沿用原线程收到主持指令和当前名单，在首次群主轮可实际调用 `group_route`；桥收到合法交卷，选中的成员按既有调度执行，同一触发只投递一次

### S-9441544179ac3022.689ddbc9fea391d9 卸任或撤销群主后使用旧工具

**已启动 Codex 成员换任后的工具目录与角色一致** · 主规格

- **WHEN** 已主持过的 Codex 成员被换下或本群撤销群主，它在下一轮以普通成员继续发言，或旧连接仍尝试调用 `group_route`
- **THEN** 普通轮有原有上下文与普通成员工具；旧路由调用被桥拒绝，不产生路由决定、调度或公开发言

### S-5d8201ec1e1e820c.cbdae29c2e2cc092 目录缺失与模型漏调分别收尾

**已启动 Codex 成员换任后的工具目录与角色一致** · 主规格

- **WHEN** 客户端在同步后仍缺少 `group_route`，或同步在有界等待内失败
- **THEN** 运行时把工具不可用或同步失败作为本次群主步骤的可归因错误；不再为本次触发启动收尾提醒 turn。若目录就绪、模型仅漏调或参数非法，则仍走已有交卷纪律

### S-bb75111f3fe2a78c.b388d573ebaaebdc 两次工具之间收到例行通知

**群成员的工具与例行 Codex 通知分别展示** · 主规格

- **WHEN** 外部成员依次执行命令、收到 thread/goal/cleared、调用 MCP 搜索，期间没有正文或轮次边界
- **THEN** 操作者看到一组两次调用，通知不会额外占行或打断分组；真正未知的 item 在现有私有诊断中仍可查

### S-3aafdc9c647a2c9b.f59dff996f085b25 失败与正常清理相邻

**群成员的工具与例行 Codex 通知分别展示** · 主规格

- **WHEN** 命令返回非零退出码或 MCP 返回工具错误，随后 Codex 发出例行清理通知
- **THEN** 群聊摘要保留失败计数，成员视图可查看真实错误，清理通知不将其覆写为成功

### S-1c0cf7016cf20dfb.6497f78a6728ca14 先说明再执行并给出结论

**Codex 单聊保留展示段落和调用顺序** · 主规格

- **WHEN** Codex 先完成助手文本 A，再调用工具，随后流式输出并完成助手文本 B
- **THEN** 单聊实时和 SQLite 重开后均可依序读取 A、工具和 B；B 作为最终回复出现一次，中途说明不会覆盖最终答复

### S-6fce3bff1c360b03.d5a4c4d5974abe30 重叠执行与终态更新

**Codex 单聊保留展示段落和调用顺序** · 主规格

- **WHEN** T1、T2 依次开始，在出现 B 后按 T2、T1 顺序结束，且一次完成通知重复
- **THEN** 两次调用按 T1、T2 保持在 B 前，原活动更新结果，计数保持为二

### S-aa34db07472a6853.119df5fa23dc8513 只有完成项或只有工具结果

**Codex 单聊保留展示段落和调用顺序** · 主规格

- **WHEN** 文本项只有完整文本通知，或工具首次可见时只收到结果
- **THEN** 仍显示该内容一次并保留首次可确定的位置；缺失的工具输入沿用参数不可用的显示语义

### S-a7bb821ed5a86f39.80a4164d69d3e72d 初始化失败或无法验证目录

**群主工具连接故障的诊断与恢复** · 主规格

- **WHEN** 已任命的 Codex 群主建立线程后，本地桥握手失败、服务目录读取出错、响应无效或超时
- **THEN** 群步骤显示有证据支持的失败阶段和恢复操作，未成功读取有效目录时不得断言缺少某个工具。本次触发在有界时间内结束，保留群主，无交卷提醒 turn、路由决定或成员派发。

### S-babc6083d1e42da4.f4508e614b7f4f2c 目录确实缺少群主工具

**群主工具连接故障的诊断与恢复** · 主规格

- **WHEN** 同一线程中目标服务的有效完整目录可读，现任群主应有的 group_route 缺席
- **THEN** 步骤报告群主工具目录不完整并指出所缺工具。目录齐备且模型漏调时继续使用既有交卷纪律。

### S-9f6d6ca705653f20.0701c229ff17c04a 连接恢复后从原群派工

**群主工具连接故障的诊断与恢复** · 主规格

- **WHEN** 本地连接恢复，用户在原群发送新的非定向任务，Codex 仍是群主
- **THEN** 系统在现有身份和可恢复的成员线程上完成工具检查，群主可调用 group_route 选人，被选成员按该决定执行；旧失败触发不被重放。

### S-2d911e64f6f3b99c.eb72d63d044855fd Codex 在错误的多个字段重复输出同一地址

**成员工具服务地址在诊断中的脱敏** · 主规格

- **WHEN** Codex 错误行在路径字段和内嵌 URL 中均带成员令牌
- **THEN** 新产生的应用日志、错误尾部、群聊提示和轻量连接诊断都不包含该令牌，仍能定位失败服务、阶段和端口。

### S-524e3bd55f877ad2.8710092269549afd 仅有桌面 App 或 CLI 需要登录

**Antigravity 发现、身份与执行隔离** · 主规格

- **WHEN** 用户只安装桌面 App，或选择未登录的 CLI
- **THEN** 区分缺少 CLI、协议不可用与需要登录，给出恢复入口，不启动桌面端、不复制令牌、不影响其他目标

### S-2724a6db77afaa78.33e337fed94387ba 单聊自主执行

**Antigravity 发现、身份与执行隔离** · 主规格

- **WHEN** 已登录用户在指定工作区下达需要读取、写文件、执行命令并核对结果的任务
- **THEN** 同一轮可自主完成并展示真实结果，无额外逐项审批或无人接收的等待。账号强制策略导致无法执行时如实报告受影响的动作，不声称已验收

### S-79f47e0b0639c198.8fcc6edbb3ab3230 跨进程恢复

**Antigravity 原生恢复和投递** · 主规格

- **WHEN** 首轮成功，应用重启后同一成员再次执行，公告或名册已有变化
- **THEN** 恢复同一 CLI 会话，注入当前情境，只投递未送达的可见增量，恢复重放不产生新气泡、工具执行、重复计量或交卷

### S-55e68ab87ce60799.433351cdc895a798 连接暂时失败与确实丢失

**Antigravity 原生恢复和投递** · 主规格

- **WHEN** 恢复因登录或通信失败，或 CLI 确认该账号对应的会话已丢失
- **THEN** 前者保留 ID 和水位供恢复，后者告知历史边界并用当前触发情境重建。失败和取消不推进水位，不自动重放可能已执行的副作用

### S-e3ba6ab04b6b2167.4a9a4a9341ca654e 交错通知与重开

**Antigravity 事件、计量与停止** · 主规格

- **WHEN** 先说明、并行调用两个同名工具、逆序完成、输出结论，伴随重复完成和未知通知
- **THEN** 实时及重开历史保留顺序、各自参数和成败，正文与计量不重复，未知通知可诊断且不致中断，群内私有内容不可公开

### S-b597bbafed357bbf.871d2ad20ffffed0 取消后立即再发

**Antigravity 事件、计量与停止** · 主规格

- **WHEN** 在启动、恢复、工具执行或等待权限期间取消，随后再次发送
- **THEN** 结束待答请求和旧轮，必要时在关闭时限后回收自有进程树，取消无成功行，旧通知不污染新轮，新轮可继续

### S-8db71196cb60e030.581b2ed980720ae6 同名服务并发

**Antigravity 工具桥与图片交付** · 主规格

- **WHEN** 两名成员并行执行，选择不同工具，随后旧连接再次调用
- **THEN** 各自只可调用获授权工具，旧连接无副作用，错误和活动不串人。单聊无群工具，懒加载也能完成实际调用

### S-c3fe2f55d56dc3d9.8e1662db74063f1f 看图与出图

**Antigravity 工具桥与图片交付** · 主规格

- **WHEN** 用户发送图片、成员按需读取公开附件、调用应用生图，或原生运行器报告生成产物
- **THEN** 沿用 Codex 的附件未直传提示和显式读图。可读的真实图片按来源导入，同一生成只提交一次，结果未知不自动补单。重开可读，未交卷私图不公开，不以应用工具结果证明原生导入已验证

### S-f5b1e5f9cf50dd15.dac49de37cc8d1a2 两名成员与模型发现

**Codex 运行环境拥有独立会话存储** · 主规格

- **WHEN** 两位成员先后发起对话并刷新可用模型
- **THEN** 版本检查、协议检查、模型查询和对话均使用隔离目录，成员的状态索引互不覆盖，桌面用户会话没有新增记录

### S-d594ebd1cd08bd86.8f355308ee0ae442 恢复原线程

**Codex 运行环境拥有独立会话存储** · 主规格

- **WHEN** 重启后同一成员继续聊天
- **THEN** 系统按原线程 ID 续聊，沿用增量投递与当前工具权限，生成的图片可从独立目录读取

### S-87a1b56a99f4e283.32519169b66e2580 账号和路径边界

**Codex 运行环境拥有独立会话存储** · 主规格

- **WHEN** 本环境已有 Codex 登录或使用普通测试环境
- **THEN** 同一环境可复用自己的登录，普通测试不得自动继承真实凭据。系统不得复制、链接或改写桌面登录文件，目录重定向不得造成向桌面回写

### S-baee4a0d6340a9bb.d9c250dcf2be2005 历史线程可以延续

**旧 Codex 线程的迁移与归档受归属校验保护** · 主规格

- **WHEN** 成员绑定、旧索引和会话元数据一致且复制成功
- **THEN** 在隔离目录恢复同一 ID。成功完成下一次投递并保存水位后，只有来源未变化且再次核对归属成功时才可归档对应原记录

### S-2d584c43531fc1ca.9bfb250031f86a9d 原件不可信或续聊中断

**旧 Codex 线程的迁移与归档受归属校验保护** · 主规格

- **WHEN** 来源越界、创建方不符、线程 ID 不符、续聊失败或原件有新内容
- **THEN** 保留原件，不改写其它会话，不将未验证迁移报告为成功，不向原目录回退写入

### S-c2b21379f17e125e.5311f28ee58a3ec3 多页读取总耗时超过启动等待

**Codex 目录发现按页等待** · 主规格

- **WHEN** 连接已就绪且各页按时返回新游标，读取总时长超过一次启动等待
- **THEN** 最终目录包含所有页面且顺序正确，不重复启动进程

### S-9ea1bc8019e68f07.6a1165d9d497a527 目录无法继续

**Codex 目录发现按页等待** · 主规格

- **WHEN** 游标重复、连接停滞、授权失效或发现被取消
- **THEN** 结束本次发现并说明原因，不覆盖此前完整目录或混入另一个身份的缓存

### S-f94dc3727f65cde8.4d741cb08a978e3f 外部成员继承视频工具但没有本地文件读取权限

**外部成员的视频阅读结果** · 主规格

- **WHEN** 外部成员的模板继承了精读工具，成员子集允许该工具，但本地文件读取未获准
- **THEN** 列表与内部成员使用同一工具解析规则。有权读取的已发布视频可按引用精读，传入本机路径不能扩大访问范围，桥也不得把路径当成用户粘贴动作

### S-a13bc468149635df.5b4c6a62cd90ac82 外部桥只接收单图

**外部成员的视频阅读结果** · 主规格

- **WHEN** 外部成员经只允许单图结果的桥查看概览并精读多帧
- **THEN** 概览可用一张拼图，精读每页一帧并提供正确的下一位置。无图片通道时仅按授权提供视觉委托或明确限制

### S-69764063860913bf.b9d9dfd78e870f5f 外部成员使用视频

**外部成员的视频阅读结果** · 主规格

- **WHEN** 外部成员在有效权限内读取视频片段并提交本人可公开的视频
- **THEN** 工具结果遵守同一帧顺序与预算，公开消息只包含显式提交的附件，重放不泄露私有帧或重复提交

### S-50c7252eba52e2eb.49912c3be8cc8925 外部成员使用过期目录

**外部成员的普通工具拒绝与发言纠正分离** · 主规格

- **WHEN** 当前绑定仍有效，先前列出的普通工具已被撤销或参数不合法
- **THEN** 桥拒绝执行，返回可归因的私有错误，允许重新列举和合法答复。重复失败不扣交卷预算，重复传输不造成额外执行，已经交付的发言不重发。无进展时宿主按成员步骤限制后续操作并允许合法收尾

### S-544123e1328d4559.03c9984b8ef9a9a6 失效身份与非法交卷

**外部成员的普通工具拒绝与发言纠正分离** · 主规格

- **WHEN** 请求来自无效绑定，或合法成员提交非法发言或路由
- **THEN** 无效绑定不得进入成员上下文或写入任何消息。非法交卷按原规则纠正和去重，工具纠错不能规避交卷限制或暴露令牌

### S-47fbd45a8a6d3fc3.0c1f96b931a0a455 认领工单后同轮推送 `notifications/tools/list_changed` 并支持零重拉直接执行

**外部工具桥支持 `tools/list_changed` SSE 实时推送以配合同轮授权刷新** · 主规格

- **WHEN** 外部成员模板已勾选 `write_file`/`edit_file`/`run_command`，外部客户端完成 `initialize`、建立 `GET /mcp/codex` SSE 连接并完成轮初 `tools/list`，成员先在未认领前调用 `write_file`，随后在同一轮调用 `group_work(action="claim")` 并直接调用已勾选工具
- **THEN** `initialize` 响应包含 `capabilities.tools.listChanged = true` 与非敏感 `mcp-session-id` 响应头；认领前调用 `write_file` 返回 `execution_permission_required`；`group_work(claim)` 成功后 `GET /mcp/codex` SSE 流立即收到 `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}` 事件，且客户端无论是否重拉 `tools/list`，在同一轮内均可直接执行已解锁的写盘/命令工具（若重拉 `tools/list`，对应描述前缀同步切换为已授权）

### S-42f5013edbdee326.ac822bd837b818f4 释放、撤回或自动认领导致有效授权变化时推送通知并拒绝旧写调用

**外部工具桥支持 `tools/list_changed` SSE 实时推送以配合同轮授权刷新** · 主规格

- **WHEN** 外部成员释放工单、工单被撤回或自动认领引起实时 `offered()` 授权集合变化
- **THEN** 桥端向活跃 `GET /mcp/codex` SSE 订阅者推送 `notifications/tools/list_changed`，任何滞后的已撤权工具调用均被桥端以 `execution_permission_required` 拒绝，且重新请求 `tools/list` 时对应工具描述恢复为待认领标注（或于 `closing` 态下不再宣告）

### S-2634b5b3849dd393.aeca3070ffe1beb7 轮次结束或客户端断连时安全回收 SSE 流与槽位

**外部工具桥支持 `tools/list_changed` SSE 实时推送以配合同轮授权刷新** · 主规格

- **WHEN** 外部成员当前轮结束（`Guard` 释放）或外部客户端主动断开 `GET /mcp/codex` 连接，或 SSE 流空闲超过 15 秒
- **THEN** 空闲超过 15 秒仅输出心跳不断流；轮次结束或断连时 SSE 流立即关闭、工作进程转发任务被回收且常规资源请求槽位不受长连接占用影响

### S-ca1a7d711c0b0b6e.f5808243513a4729 新建外部执行目标模板默认带齐编码工具

**外部执行目标新建模板默认推荐群聊编码所需工具** · 主规格

- **WHEN** 客户端调用 `template.list`（含 `includeLocalCodex: true` 或 `includeLocalAntigravity: true`）或在模板页新建选择 Codex/Antigravity 执行方式的模板
- **THEN** 对应 `executionTargets[].recommendedTools` 包含当前运行时可用的 `read_file`、`write_file`、`edit_file`、`run_command` 等基础编码工具，且模板工具说明准确提示群聊桥接关系；用户取消勾选某工具后保存仍以用户选择为准

### S-50d79f8b4b8f7cd1.fe36035fc75ed736 外部成员实时阶段与工具调用同步反映在 `runningSteps` 且交卷后重复调用给出明确引导

**外部成员投递尊重 `history_labels` 且阶段/工具进度同步至活跃步骤** · 主规格

- **WHEN** 外部 Codex 成员起跑并依次经历 `starting`/`thread`/`sending`（或 `recovered`）阶段、通过 MCP 桥执行 `group_work(claim)` 与 `run_command`，随后先调用 `group_react` 合法交卷再尝试调用 `group_work`
- **THEN** `runningSteps` 与 `group.step.progress` 实时反映阶段、`activeTool` 与递增的 `toolCallsCompleted`（不含任何工具参数或私有正文；重建首轮 `recovered` 不被 `"sending"` 覆写），工具结束即清空 `activeTool`；交卷后的重复 `group_work` 调用返回包含 `本轮已提交` 与明确收尾引导的错误文本且不修改工单状态

### S-dd873f81f1c55495.6b99396b7eab5274 `account/read` 或投递前 RPC 瞬时 `-32603` 自动退避恢复

**Codex 投递前瞬时 RPC 错误有界退避重试** · 主规格

- **WHEN** 群聊或单聊成员启动 Codex `Server` 时，`account/read`、`thread/resume`、`thread/start` 或 `mcpServerStatus/list` 首次返回不含 `unauthorized` 标记的 JSON-RPC `-32603`（或投递前子进程瞬断 EOF），第二次启动返回正常结果
- **THEN** 核心关闭失败的 Codex 子进程并退避重试（最多 2 次），在第二次成功建立会话并正常完成本轮投递与回复，不因单次瞬时抖动中断整条反应链，`gatewayAttempts` 仍准确计为 1 次实际 `turn/start`，且 `Server::open` 重试不破坏首次 `open_thread` 的缺失 thread 重建恢复

### S-ac465c3ac60164c0.8324966c9d510138 鉴权失效（含 `-32603 + unauthorized`）、未登录、参数错误、明确退出码与已投递后错误绝不重试

**Codex 投递前瞬时 RPC 错误有界退避重试** · 主规格

- **WHEN** 投递前任一 RPC（含 `account/read`、`thread/resume`、`thread/start`、`model/list`、`mcpServerStatus/list`）返回 `401` / `403` 或 `codexErrorInfo == "unauthorized"`（即使同时携带 `code = -32603`），或返回 `login_required`、`-32601`（`modelListUnsupported`）、`-32602`、带明确退出码的子进程退出（`Codex App Server 退出，退出码 ...`）、`Codex thread missing`、`cancelled`，或 `turn/start` 发出后发生任意 RPC/流式错误
- **THEN** 核心立即按原有语义处理（`Codex thread missing` 走既有重建恢复路径；其余直接返回对应错误），MUST NOT 触发瞬时退避重试，MUST NOT 重复投递 `turn/start`

### S-6f1d60465cf1092a.aef8cced7210e3d6 退避休眠或启动阶段收到取消或超时立即回收子进程

**Codex 投递前瞬时 RPC 错误有界退避重试** · 主规格

- **WHEN** 外部成员在启动握手、`account/read`、`open_thread`、`catalog` 或瞬时错误退避等待窗口内收到整链取消、`group.step.skip` 或外层超时
- **THEN** 等待立即中断并返回 `cancelled`/超时错误，已完成启动的 Codex 子进程树被显式关闭回收，不再发起后续重试也不残留孤儿进程

### S-799b846de2490907.3072cfca831e1b78 外部成员后台命令被终止后收到本人 `operator_killed` 通知且与他员严格隔离

**外部成员接收本人后台作业私有终态通知** · 主规格

- **WHEN** 外部 Codex 成员 A 的后台命令经 `group.job.kill` 终止生成带 `reason = "operator_killed"` 的本人 `job-settled` 私有通知，且同群成员 B 存在自己的私有工具调用与通知
- **THEN** 成员 A 下一轮外部输入收到自己的 `job-settled`（含 `operator_killed`）通知且不含成员 B 的任何私有内容；本轮成功完成后对应待投递条目被确认消费不再重复投递，若本轮在完成前失败则保留供下轮重送

### S-0903031b2a18447d.aaf2061beb6796c2 窗口打满并延迟 ACK 4 秒不触发 Codex 背压强杀，主错误不被尾帧报错掩盖

**Codex 事件背压对齐 30s 截止期且收尾关闭不掩盖主错误或误作废已完成轮次** · fix-codex-shutdown-incomplete-and-child-isolation (ADDED)

- **WHEN** 核心消费事件填满 `STREAM_WINDOW` 并延迟 ACK 4 秒（短于 30 秒 `OUTPUT_DEADLINE`），或外部执行器在轮次中途经 `run.next()` 返回宿主错误终态提前退出
- **THEN** 4 秒延迟期间 Codex 运行器等待流控额度并在恢复消费后正常结束，不触发 `codex_event_backpressure` 强杀；当确实返回宿主主错误时，`deliver()` 原样保留该主错误而不被「外部执行器尾帧未完整保存」覆盖

### S-8850669b21b10376.57e53c83a0370a60 `turn/completed` 后慢退出且已干净排空并确认回收时不作废本步

**Codex 事件背压对齐 30s 截止期且收尾关闭不掩盖主错误或误作废已完成轮次** · fix-codex-shutdown-incomplete-and-child-isolation (ADDED)

- **WHEN** Codex 外部执行器仅发送一次 `turn/start` 并正常返回 `turn/completed`，随后在 `closeInput` 阶段超过 `shutdown_timeout_ms` 触发 `codex_close_timeout`，但进程树被确认回收且 stdout 剩余帧全部排空至 EOF
- **THEN** 本步保留成功结果而不报错失败；若改为 `codex_job_reap_timeout` / `codex_stdout_drain_timeout` / `host_drain_timeout` 或 `Run::cancel()` 导致宿主终态缺失，仍严格判定 `tail_failed` 并中止后续操作
