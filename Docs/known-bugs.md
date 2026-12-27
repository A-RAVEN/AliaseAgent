# Known Bugs

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。 历史材料保留原结论及限制，不作为新的取证指令。

## 群聊里的 Markdown 表格和普通换行

2026-12-22 本机开发版，原群「交互修复 · 开发协作 · 9b949fc」。消息 1734 的文件标题对应表在默认聊天里显示为带竖线的连续文字。1763 的两行原文也被排在同一段。CLI 能读回原始换行，数据完整。截图见 build/compact-group-53322cf/C-default.png 和 C3-default.png。本次群调度变更未修改 Markdown 渲染。

## 网关成员可能执行工具子集之外的工具

2026-12-11 在 Windows 1.1.0 发布核心的隔离副本上，普通网关群主的持久化 `toolsSubset` 只有 `read_file`。同一成员的活动与消息记录中出现两次已完成的 `run_command` 和对应输出。群任务发送 ID 为 `cfacf992-db5e-479c-abaa-15a592bf58ec`。当次没有记录发给供应商的工具定义清单。

群主的附加工具是 `group_route`。现有 `Agent` 执行路径把模型返回的工具名交给执行器时缺少成员权限复核。阶段 2 迁移工具执行时，按每轮实际授权集合在分派前校验，覆盖串行和并发路径，并验证拒绝后没有工具副作用。

## model_gateway: SSE dispatch overwrites HTTP error on_done code

**来源**: `add-cpp-sidecar-tests` proposal（已归档）
**发现日期**: 2026-07-19
**相关文件**: `sidecar/src/model_gateway.cpp`, `sidecar/test/http_client_test.cpp`

### 症状

`http_client_test.cpp:274` 测试失败：
```
HTTP: 400 error body captured and logged
  REQUIRE( s_done_code == -1 )
  with expansion: 0 == -1
```

### 根因

`model_gateway.cpp` 在 HTTP 状态码检查之前先 dispatch SSE 事件：

```
curl_easy_perform() 完成
  ↓
dispatch_events()  ← SSE body 里有合法事件 → 触发 on_done(0, ...), done_dispatched = true
  ↓
http_code >= 400?  ← 检测到 400，想调 on_done(-1, ...)，但 done_dispatched 已经是 true，被跳过
```

HTTP 400 响应的 body 如果包含合法的 Anthropic SSE 事件（如测试用的 `text_delta.txt` fixture），`dispatch_events` 会先解析到 `message_stop` 事件并调用 `on_done(0, ...)`（成功码），后续 HTTP 错误处理想调 `on_done(-1, ...)` 时被 `done_dispatched` 标记阻止。

### 修复思路

将 HTTP 状态码检查移到 `dispatch_events` 之前。HTTP >= 400 时应直接报错，不解析 SSE body。

---

## debug-infra: task 6.7 未完成但标记为 done

**来源**: `debug-infra` proposal（已归档）
**发现日期**: 2026-07-19
**相关文件**: `sidecar/test/ffi_tracing_test.cpp`

### 症状

tasks.md 中 6.7 标记 `[x]`（已完成），描述为"写入 300 事件 → 验证环形缓冲区回绕 + dump 输出格式"。实际代码只有 3 个基本 ring buffer 测试，未覆盖回绕和 dump 格式验证。

### 修复

`ffi_tracing_test.cpp` 补写回绕和 dump 格式测试。环形缓冲区大小 256，写入 300 事件后可验证回绕行为。

---

## add-widget-interaction-tests: ChatScreen 场景不足

**来源**: `add-widget-interaction-tests` proposal（已归档）
**发现日期**: 2026-07-19
**相关文件**: `test/widget/chat_screen_test`

### 症状

checkpoint C 要求 ChatScreen 至少 3 个测试场景，实际只写了 2 个（DI 注入 + 构造函数默认值）。

### 修复

`chat_screen_test` 补至少 1 个场景。---

## sidecar_api: ensure_search_infra 无限递归

**来源**: `add-web-search` proposal
**发现日期**: 2026-07-19
**已修复**: 是 (2026-07-20 永久修复)
**相关文件**: `sidecar/src/sidecar_api.cpp:123`

### 根因

C API 包装函数 `ensure_search_infra` 和 C++ 实现函数 `ensure_search_infra` 都在全局命名空间。`::ensure_search_infra(const char*)` 被编译器解析为 C API 自身而非 C++ 实现 `ensure_search_infra(const std::string&)`。栈溢出 → ACCESS_VIOLATION。

同一 bug 也影响了 `web_fetch`（sidecar_api.cpp:174），但直到 2026-07-20 AI 首次调用 web_fetch tool 才触发。

### 修复

- **临时** (2026-07-19): `::ensure_search_infra(std::string(...))` 强制重载选择。
- **永久** (2026-07-20): C++ 实现函数重命名为 `ensure_search_infra_impl` 和 `web_fetch_impl`，彻底消除命名冲突。

---

## subprocess: 起进程失败时只回一个不说明原因的空结果

**来源**: `add-command-tool`（活跃 change，任务 1.7 记下的既有问题）
**发现日期**: 2026-10-04
**相关文件**: `sidecar/src/subprocess.cpp`（`start_process_wide` 与它的 Windows 调用点）

### 症状

`subprocess::run` 起不来子进程时，`Result` 里只有 `started=false`、`exit_code=-1`，**既没有 `GetLastError()` 也没有任何文字说明**。调用方无法区分"可执行文件不存在"、"工作目录不存在/名字非法"、"命令行太长"这几种完全不同的原因。

实测现场（2026-10-04，把 `cwd` 指到一个已存在的中文目录、但用错了字符串形态时）：返回 `started=0 exit=-1`，而真实原因是 `GetLastError=267`（`ERROR_DIRECTORY`，目录名无效）——这个数字只有单独插桩才看得到，工具返回给模型的那一层什么也看不到。

### 修复思路

`Options` 增一个"失败原因"出口（或让 `run` 在 `started=false` 时把 `GetLastError()` 与格式化后的文字放进 `stderr_data`/新字段），让上层能把它拼进给模型的说明里。改它会把变更的验收范围扩成"执行器的错误报告"，所以 `add-command-tool` 只记账不修。

---

## sidecar_test: TempDir 清理在含非 ASCII 名的目录上失效

**来源**: `add-command-tool`（活跃 change，任务 1.7 记下的既有问题）
**发现日期**: 2026-10-04
**相关文件**: `sidecar/test/temp_dir.h`（`TempDir` 的析构与 `remove_all`）

### 症状

`TempDir` 析构时用 **ANSI 版**的 `FindFirstFileA` 遍历自己的目录。当目录里存在名字含非 ASCII 字符的子目录（例如用例里建的 `中文目录`）时，遍历失败 → 走兜底 `rmdir` → **非空目录删不掉，静默失败**，于是系统临时目录里会留下一个 `st_XXXX.tmp` 空壳。

复现：跑一次含"在临时目录下建中文子目录"用例的 `sidecar_tests.exe`，然后数 `%TEMP%\st_*.tmp` 的个数；实测一次会话能留下 10 个。

### 修复思路

`remove_all` 改走宽字符接口（`FindFirstFileW` / `DeleteFileW` / `RemoveDirectoryW`），其余逻辑不变。同类的 ANSI 接口在本仓库还有几处（`browser.cpp` 的 `start_worker` 自起进程），一并由"宽字符改造"这个方向处理，但都不在 `add-command-tool` 的范围内。

---

## agent-config: `tools` 白名单被解析但从未用于过滤工具定义

**来源**: `add-command-tool`（活跃 change，任务 8.5 记下的既有问题）
**发现日期**: 2026-10-04
**相关文件**: `lib/models/agent_type_config`（字段与序列化）、`lib/main`（`_toolDefs` 的组装）

### 症状

配置里 `agent_types.<名字>.tools` 这个列表**看起来**是"这个 Agent 能用哪些工具"的白名单，写它却**不产生任何效果**：模型仍然能看到全部工具（`read_file`、`write_file`、`edit_file`、`list_dir`、`get_current_time`、`glob_file`、`grep_file`、`run_command`，以及条件注册的 `web_search` / `web_fetch` / 四个 `browser_*`）。

核实方式：全 `lib/` 范围内搜 `\.tools\b`，只命中 `AgentTypeConfig` 自己的字段声明与 `toJson`/`fromJson` —— **没有任何一处读它来过滤 `_toolDefs`**。第一次启动写出的配置里默认写着 `"tools": ["read_file", "list_dir"]`，这个默认值同样不生效。

### 修复思路

在 `_initSearchAndTools` 组装完 `_toolDefs` 之后，按当前 Agent 的 `tools` 列表做一次过滤（空列表是"全给"还是"什么都不给"要当场定死并写进规范）。这是一处独立的行为改动（会改变模型看到的工具集合，也会影响 `test/unit/user_docs_test` 的"注册的工具都在文档里"那条检查），所以不在 `add-command-tool` 里顺手改。

## sidecar_test: `Rate guard` 用例依赖真实网络，离线必红

**来源**: `add-image-input` 第二轮编译验证（tasks 17.2）
**发现日期**: 2026-10-24
**相关文件**: `sidecar/test/search_provider_test.cpp`（用例 `Rate guard: rapid-fire 5 consecutive ZhipuAI searches`）

### 症状

跑 `sidecar/build/windows/Debug/sidecar_tests.exe`（或 `ctest --test-dir sidecar/build/windows -C Debug`）时整包失败：

```
[rate-guard live] 0/5 succeeded, 5 errors, 11176ms total
ZhipuAI: connection error — Could not connect to server
search_provider_test.cpp(1956): FAILED:
  REQUIRE( success_count == N )
with expansion:  0 == 5
test cases: 343 | 342 passed | 1 failed
```

`ctest` 把整包当一个 test 跑、默认不带失败明细，所以外部只看到 `exit=8`；要看是哪条必须直接跑 `sidecar_tests.exe`。

### 根因

这条用例要连真实的 ZhipuAI 搜索接口。无外网（或该服务不可达）时 5 次全失败 ⇒ 断言必红。与代码好坏无关，是"联网用例没有离线开关"的设计问题。

### 现状与规避

第二轮验证的判据写成"失败数不得超过基线（也是这 1 条）"，所以没有卡住。要它变绿得让它能按环境变量或 Catch2 tag 排除 `[live]`，属于独立改动，尚未立项。

## widget_test: `browser_worker_test` 偶发 `worker response timeout`

**来源**: `add-image-input` 第二轮编译验证（tasks 17.5）
**发现日期**: 2026-10-24
**相关文件**: `test/integration/browser_worker_test`（失败点约在 396 行的 `expect(r0['ok'], isTrue)`）、sidecar 的浏览器 worker

### 症状

全量 旧版测试套件 偶发 1 红：

```
[OBS] navigate -> {"ok":false,"error":"worker response timeout"}
test\integration\browser_worker_test 396:7
  Expected: true
    Actual: <false>
```

### 已核实的性质

- 该文件里 `MessageBubble` / `ChatScreen` / `pumpWidget` 命中 **0** 处，与聊天界面无关；
- **同一份代码**重复跑：第一次 `+17 -1`，第二次 `+18 All tests passed!`；
- 把当时正在改的 `lib/ui/message_bubble` 临时 stash 掉跑同一用例，也是全绿。

⇒ 判断为真实浏览器子进程的响应超时抖动，不是某次改动的回归。

### 修复思路

把 worker 的等待上限做成可配置项，或在该用例里放宽等待并写明依据；数字来源必须指出现有常量在哪个文件，不许再凭空发明一个毫秒数。

## sidecar: `web_search` 被进程级互斥锁整体串行，同一轮多个搜索没有时间收益

**来源**: `parallelize-readonly-tool-calls`（任务 1.3，本 change 只披露不改锁）
**发现日期**: 2026-11-04
**相关文件**: `sidecar/src/search_provider.cpp`（`dispatch_web_search` 里的 `static std::mutex g_dispatch_mutex`）

### 症状

`dispatch_web_search` 一进函数就取进程级互斥锁，函数体全程持锁。因此即便 Agent 把同一轮里的多个 `web_search` 并发启动，它们在 sidecar 内部仍会一个接一个执行：并行化对 `web_search` 不产生时间收益（`web_fetch` 与其余只读工具不受影响，收益照常兑现）。

### 根因

函数里的注释原文（`dispatch_web_search` 开头）：

> 进程级互斥（change add-context-handles 任务 1.7）：provider 实例、凭据、限流计数与探测结果都是应用级共享状态，两个上下文同时搜索会并发改写它们。串行执行，每次的请求与结果各自封装，不会有半个结果混进来。

即：provider 实例、凭据、限流计数与探测结果都挂在进程级静态量上，没有按上下文隔离，只能靠一把全局锁串起来。

### 期望方向

把 provider 实例、凭据与限流状态下沉到上下文（与 `add-context-handles` 对工作区/文件版本表/spill 序号做过的处理同形），之后 `dispatch_web_search` 才能按上下文并发。

### 重新考虑时机

另立 change 时。`sidecar/test/context_ownership_test.cpp` 的既有用例（"两个上下文并发 web_search 时假 provider 一次只看到一个在跑"）把当前串行钉成了受保护行为，改锁必须同时改那条用例并说明依据；本 change 不动它，只在用户文档如实披露。

---

## 窗口版 live 用例在发消息前调 `setCurrentWorkspace`，自上下文句柄化起必报 `no current session`

### 症状

2026-11-04 `parallelize-readonly-tool-calls` 的 live 用例（`integration_test/tool_parallelism_live_test`）首跑 3 秒即失败：`Expected: null / Actual: 'no current session'`（断言消息"setWorkspace(仓库根) 必须成功"）。既有窗口版 live 用例（`browser_live_test`、`live_file_tools_test` 四处、`live_image_read_tool_test`、`live_image_capability_gate_test`）用的是同一调用形态（`pumpWidget` 后立刻 `chatState.setCurrentWorkspace(...)`），自句柄化后无一实际跑过，预计同样会挂。

### 根因

`setCurrentWorkspace` 自提交 `778b933`（2026-11-01，feat: 为工具与模型请求引入独立上下文句柄）起带守卫：`_currentId == null` 时直接返回 `'no current session'`（工作区归上下文所有，必须先有会话句柄）。而启动路径 `_loadSessions` 只在"库里已有会话"时才设 `_currentId`；live 用例的 `setUp` 用 `DatabaseService.openAt(tempDir)` 开**空库**，空库下真正的建会话兜底挂在发消息路径（`_sendMessage` 开头 `_currentId == null → _newChat()`）——所以真实产品首次发消息不受影响，纯用例时序踩坑：它们都必须在**发消息之前**设工作区。

### 期望方向

已受影响用例统一补一步"点界面上真实的 New Chat 按钮建会话再 setWorkspace"（`tool_parallelism_live_test` 已按此修复并实测）；更彻底的做法是给 `integration_test` 加共享的启动助手（确保当前会话），由后续 change 统一处理各用例的重复样板。

### 重新考虑时机

下一个动 `integration_test` 窗口版用例的 change 顺手收敛；或任一上述用例下次真跑到 `no current session` 时即为本条复现。

## load_skill / read_file：附属文件的非 ASCII 文件名在 C++ 窄字符路径 API 下可能取不到

**来源**: `add-skill-mechanism`（任务 10.1 登记；design Risks 项如实落账）
**发现日期**: 2026-11-07
**相关文件**: `sidecar/src/skill_tool.cpp`、`sidecar/src/tools.cpp`（既有同源面）

### 症状

技能附属文件（`load_skill(file=…)`）的名字若含非 ASCII 字符（如中文），C++ 侧可能报"文件不存在"类可见错误而取不到内容；不是静默返回空，模型与用户能看到原因。

### 根因方向

与本仓库 `read_file` 的现状同源、非本 change 新增缺陷：C++ 文件路径走窄字符 API（`GetFullPathNameA`/A 系函数），非 ASCII 路径的解析依赖 ANSI 码页，UTF-8 字节在部分系统码页下解析不到真实文件。技能目录名本身受规范约束（`name` 仅小写字母/数字/连字符）不受影响，受影响的只有附属文件与正文文件名。

### 证据

`sidecar/test/skill_tool_test.cpp`（tag `[skills]`，2026-11-07 实测 97 assertions/15 cases 全绿）的夹具文件名全部 ASCII；没有任何用例证明中文附属文件名能取回。

### 重新考虑时机

出现统一把 sidecar 文件 API 改宽字符（`GetFullPathNameW`/`_wfopen`）的 change 时一并修复并补非 ASCII 用例；在那之前 `Docs/user-guide/skills.md` 的已知限制节已如实写明"附属文件的名字目前建议只用 ASCII"。

## sidecar_worker 集成测试：并发 grep_file 与串行结果"逐字节一致"断言是顺序竞态

**来源**: `refresh-skill-catalog-each-turn` apply 阶段全量测试暴露（2026-11-08，两次全量 + 多次单跑复现）
**发现日期**: 2026-11-08
**相关文件**: `test/integration/sidecar_worker_test`（「同一上下文并发 3 个 grep_file」用例的断言②）、`sidecar/src/tools.cpp`（`grep_file` 的 rg argv 无 `--sort`）

### 症状

旧版测试套件 全量偶发 −1：并发版与串行版 `grep_file` 的 JSON 结果"逐字节一致"断言失败，但两者的命中集完全相同，只差**文件块的先后顺序**——且每次失败时交换的位置都不一样（有时 `tool_catalog`/`tool_group_planner` 互换，有时 `agent`/`setup_dialog` 互换）。单跑同一用例有时绿有时红（2026-11-08 实测：1 次绿、其后 9 次全红）。

### 根因

`grep_file` 透传 ripgrep 的多线程 walker 输出顺序，argv 里没有 `--sort`。直接对 `lib/` 连跑 5 次 `tools\rg.exe --json -n --no-require-git -e kBaseToolNames lib`，5 次文件顺序全不同（实测留档）。用例把两次**相互独立**的 rg 调用结果做逐字节相等比较，等于在赌两个随机顺序恰好一致——是测试自身的过强断言，不是产品行为错误（命中内容、计数都正确），也与触发它的 change 无关（本 change 的 diff 不含任何 C++/grep/worker 代码；错序位置逐次不同亦证明非确定性而非回归）。此前多个 change 全量绿只是竞态未发作。

### 期望方向

二选一，需独立 change（本 change tasks 无此任务，按"代码必须对应 tasks.md"未顺手改）：① 产品侧给 `grep_file` 的 rg argv 加 `--sort path`，输出顺序确定后并发/串行自然逐字节一致（用户可见的 grep 结果顺序从"随机"变"按路径排序"，属行为变化，需 spec 同步）；② 测试侧改为无序比较（同一路径+行号集合相等即可），"结果不串"的本意（三次并发请求的结果互不混淆）不受影响。

### 重新考虑时机

下一个动 sidecar 工具或该测试文件的 change 顺手收敛；或全量测试再因此条 −1 时即为本条复现。

> **2026-11-18 更新**：web-ui-core-shim §6 期间此条稳定复现（单跑 3/3 红），用户拍板取方向②——测试②改为 `canonicalMatches`（按 path+line 排序后比集合），保留"结果不串"本意，未动产品代码。改后 3/3 绿。方向①（产品加 --sort path）仍未做。

## web 验证页：工具轮助手消息渲染成空气泡，真回复被淹没

**来源**: 用户实测反馈（2026-11-21，web-ui-core-shim 最小验证页）
**发现日期**: 2026-11-21
**相关文件**: `web/src/App.tsx`（`assistant.message` 事件处理 + `messages.map` 渲染）、`lib/core/event_serialization`（`serializeMessage`）

### 症状

web 验证页里"很多 agent 回复直接不显示"，并出现大量空的 ASSISTANT 气泡。

### 根因

实测（WS 探针查运行中核心）：会话「你是谁」62 条助手消息中 56 条正文为空（只带 tool_calls 的工具轮）、仅 6 条有正文；回复文本核心都发了、库里也存着（如有 contentLen=2847 的新闻简报）。最小页把**每条持久化助手消息都渲染成气泡**（`messages.map` 不区分空正文），56 个工具轮空气泡把 6 条真回复淹没。两个具体缺陷：① 空正文工具轮消息渲染成独立空气泡；② 助手消息上的 `toolCalls`/`thinking` 未被渲染（只渲染 `content`），工具活动仅靠独立 `tool.call` 卡片。且 live 与 history 不一致：live 的 `assistant.message` 处理有 `content.length>0` 守卫会丢弃空正文消息，history 加载却全渲染成空气泡。

### 期望方向

属 F-002（工具/思考卡片默认折叠单行）那一层，完整聊天屏 change 解决：空正文工具轮消息不渲染成独立空气泡，其 toolCalls/thinking 折叠成工具卡；助手消息的 toolCalls 内联渲染；live 与 history 处理一致。

### 重新考虑时机

完整聊天屏 change（TODO.md 已登记）；或用户要求先给最小页打补丁时。

> **2026-11-22 已修**：change `web-chat-screen` 落地——空正文工具轮每 toolCall 渲染单行折叠卡（不产生空气泡）、toolCalls/thinking 内联渲染、live 与 history 经按 id 合并/归一/去重一致、最终消息聚合 toolCalls 去重。vitest 逻辑用例 + puppeteer 真实渲染用例覆盖。

## 用户库历史遗留孤儿消息（会话已删、messages 行仍在）

**来源**: web-management-ui §5.3 视觉验收后只读核库（2026-11-22）
**发现日期**: 2026-11-22
**相关文件**: `lib/services/database_service`（`_onConfigure` PRAGMA foreign_keys / messages 表 ON DELETE CASCADE）、`lib/services/session_repository`（`delete`）

### 症状

用户真实 `~/.aliasagent/aliasagent.db` 里 256 条 messages 的 session_id 不在 sessions 表（38 个历史会话 id，仅 2 个会话存活）。验收前备份与验收后计数相同（256），属历史遗留，非 web-management-ui 引入。

### 根因

当前删除路径级联正确：`_onConfigure` 每连接 `PRAGMA foreign_keys = ON` + messages/summary_nodes `ON DELETE CASCADE`；实测新建测试会话→删除后按内容全表搜索零残留、孤儿计数不增。历史孤儿应产生于外键强制启用之前的旧版删除（具体版本未追溯，不断言）。

### 期望方向

代码路径无需改（已正确）。数据层可选一次性清理迁移（`DELETE FROM messages WHERE session_id NOT IN (SELECT id FROM sessions)`，summary_nodes 同理）；孤儿行不影响现有查询（均按 session_id 过滤），不清理也无用户可见症状。是否清理需独立 change 拍板。

### 重新考虑时机

下一个动 database_service 迁移版本的 change 顺手评估；或用户要求瘦身库体积时。

---

## web 聊天屏：长会话上翻加载时工具卡归属随分页漂移，聚合轮看起来被重置

**来源**: 用户实测反馈（2026-11-29，加载旧聊天记录）
**发现日期**: 2026-11-29
**相关文件**: `web/src/chat/render.ts`（`renderMessages` 的全局 `renderedToolIds` 去重）、`lib/services/agent`（`allTurnToolCalls` 整轮聚合写进最终消息）、`web/src/App.tsx`（`HISTORY_PAGE_SIZE`）、`lib/services/message_page`（分页读，已核正确）

### 症状

聊天记录超过一定轮数后，上翻加载旧页时有几轮「像是重置了」，只显示 1、2 条消息，其它工具活动像被隐藏。工具总数其实守恒，不是真丢。

### 根因（已用真实数据复现）

三因素叠加：① 最终助手消息把整轮 toolCalls 聚合上身（`allTurnToolCalls`，实测一条最终消息背 40 个工具）；② `renderMessages` 用全局工具 id 去重，工具卡渲染在「当前已加载消息里 seq 最小的出现处」；③ 一轮可超过页大小（`HISTORY_PAGE_SIZE=30`，实测某轮 seq322–353 长 32 条），分页把聚合消息与它的源中间消息切到不同页。先加载聚合消息时源还没到，工具挂在聚合轮；上翻把源加载进来后全局去重又把工具移回源轮——聚合轮工具卡「6→0」跳动，看起来像被重置只剩正文气泡。

### 证据（命令可核）

用户库会话 `ed3cb4db`（67 条）模拟全局去重渲染：首屏 seq>=356 时 seq385 聚合轮（27 工具）渲染工具卡=0；上翻 seq>=326 时 seq353 聚合轮渲染工具卡=6（源 322–325 未加载）；全量时 seq353 渲染工具卡=0（源加载后移回）。全量工具卡总数 81，与 60 条窗口相同（守恒）。工具 id 跨轮唯一（无 >2 消息共享 id）；后端分页 SQL 不丢不重；显示查 messages 原表非摘要。

### 期望方向

display 层工具卡只从源中间消息渲染，最终聚合消息只渲染正文（其 toolCalls 是冗余副本）；归属不随加载页漂移。模型 replay 走 `api_message_builder` 读库不受影响。须处理「单消息轮（无中间消息）」边界，避免跳过其工具。spec `web-chat-screen`「消息与工具轮渲染一致且不产生空气泡」已写「最终消息只渲染正文」，但实现的全局去重在分页下不满足该意图——属实现缺陷。修复 change：`fix-history-tool-card-attribution`。

### 重新考虑时机

由 `fix-history-tool-card-attribution` 修复；或用户再报「旧聊天某几轮被重置」时即为本条复现。

---

## 外部 harness 体验批（2026-12-05 登记；来源：Codex 实测报告 `Docs/aliasagent-harness-experience-report.md` + 用户实测 + 主循环真机验收）

> 标注【待复核】= Codex 报告的实测声称，附了复现形态与源码指针但主循环尚未亲手复核；采纳进 change 前必须先核。

### 中文路径搜索断裂【待复核，最重】

`glob_file` 把 `中文.txt` 返回成乱码 `ä¸­æ–‡.txt`（疑似 UTF-8 被按 ANSI 解读），用该路径 `read_file` 报不存在；向 `glob_file`/`grep_file` 传精确中文路径两者报 `FormatException`；ASCII 文件名里的中文内容可正常搜。搜索结果→回读的工作流断裂。期望方向：修 sidecar 搜索路径编码，验收=搜索结果直接交给 `read_file` 能打开同一文件。落点怀疑 `sidecar/src/tools.cpp`。

### 命令结果缺结构化字段【待复核】

`exit 7` 与超时都返回 `isError:false`（isError 表工具调用本身成败，语义没错），但退出码/超时标记/截断状态混在文本里，自动化要解析字符串；空输出还带两条 spill 引用。期望方向：结果另透传 `exit_code`/`timed_out`/截断状态字段，空输出省略 spill 引用。落点 `sidecar/src/command_tool.cpp`。

### spill 回读 offset 切中 UTF-8 报错【待复核】

长输出落盘回读，offset=3001 切中多字节字符即报错，改 3000 成功。期望方向：结果给可直接续读的 `next_offset`，或错误里附最近合法偏移。落点 `sidecar/src/spill.cpp`。

### 批量编辑整批拒绝不定位【待复核】

多条 edit 中一条多次匹配 ⇒ 整批拒绝（行为正确），但错误不指出是第几条、匹配在哪些行，模型要重读全文。期望方向：错误带失败编辑序号与匹配行号。

### 外部轮次长时间「正在生成…」无进度解释【用户实测】

新会话首回话曾 ~120 秒（根因=Codex 0.173 WebSocket 不走系统代理，已修：注入系统代理 env，实测降到 7.4s）；但进程启动/thread 建立/网络重试/传输回退全程界面只有「正在生成…」，慢与死无法区分。期望方向：外部轮次把阶段状态（启动进程/建 thread/重连中）外露到流式区。

### 模板编辑器对 Codex 零可发现性【用户实测】

没有 Codex provider 时模板编辑器无任何「先去 Providers 页添加」指引，用户实测找不到入口。期望方向：provider 下拉空态/无 Codex 条目时给指引行。

### 交卷循环无可见性、无人工出口【主循环实证 + Codex 报告独立指出】

系统性故障（如工具不可用）下提醒循环无限开新 turn 烧钱：2026-12-05 群主轮 39 轮空转约 15 分钟，靠人工取消止血；界面无重试次数/耗时，无「跳过该成员」。期望方向：链状态外露重试计数与耗时 + 提供跳过操作；是否加「证明卡死⇒可归因 failed」的熔断由用户拍板（撞「不许重试上限」旧裁定，未动）。

### thread 重建失忆无提示【设计已知限制，Codex 报告重申】

`thread/resume` 失败重建新 thread 后只带首轮情境+触发消息，「接着做」丢既有约定，且聊天里无恢复点标记。期望方向：重建时在聊天标出恢复点，补该成员有权看到的近期公开上下文。

### 错误/协议术语直达聊天流【类别问题】

`[外部事件] …`、`unknown_context` 等内部文本直接出现在消息流（13.1 收编了 5 类已知通知，类别未绝）。期望方向：面向用户的行说人话，协议细节进日志/成员视图。

### 群成员二次添加疑似竞态静默失败【待复核】

验收脚本连续添加两名成员时第二次静默未入库（首次正常），疑似表单重渲染竞态；手工操作是否可复现未验证。期望方向：先手工复现确认是否真实 UI 缺陷再修。

### 执行后端差异不可见【Codex 审阅】

我们的 `run_command` 拒绝工作区外 workdir，Codex 原生命令工具不受此限——同一成员两类命令后端行为不同，调用记录里不显示执行后端与实际工作目录。期望方向：工具卡标注后端与 cwd。


## 2026-12-05 · Web 界面工具验收补录

实测环境为 Windows、真实 Codex app-server 和内置 HTTP Agent，使用独立测试库。以下条目均附有复现步骤及对照，详细证据见[工具与 GUI 验收报告](tool-gui-audit-2026-12-05.md)。

| 问题 | 最短复现 / 预期 |
| --- | --- |
| 外部单聊早期取消后仍处于忙状态 | 新会话显示正在生成、首张卡出现前发 agent.cancel，两次均确认取消。首例约 180 秒仍在生成；第二例约 30 秒后新发送返回 busy。期待退出流式态并允许下一轮。[现场](tool-gui-evidence-2026-12-05/stop-after-wait.png) |
| 外部工具历史丢失参数 | Codex 通过应用桥读取带 path 的文件，展开工具卡后 input 为 {}，重开仍如此。内置模板可显示 path。期望落库及重放保留参数。[现场](tool-gui-evidence-2026-12-05/codex-detail.png) |
| 外部单聊本轮结束与历史重开顺序相反 | 同一文件任务的九张卡，刚完成时全在最终正文之后，重开后全在正文之前。卡数相同。应使同轮阅读顺序稳定。[完成时](tool-gui-evidence-2026-12-05/codex.png) · [重开后](tool-gui-evidence-2026-12-05/codex-history.png) |
| 外部浏览器工具漏「看页面」入口 | 内置、Codex 各在同一表单执行四种 browser 工具并读回标记。内置四个入口且能取图，Codex 零入口。应按真实执行工具身份识别并路由到相应上下文。[Codex 现场](tool-gui-evidence-2026-12-05/br-history.png) |
| Web 卡片忽略已落库的结构化搜索和编辑结果 | 搜索记录有 resultSections，展开卡没有可点击的 URL；编辑记录有非空 hunks，展开卡只有参数和成功文本。期望来源可打开，改动以增删行显示。[搜索](tool-gui-evidence-2026-12-05/net-detail.png) · [编辑](tool-gui-evidence-2026-12-05/edit-detail.png) |

### 复测状态（2026-12-05，change `improve-chat-tool-experience`）

以下状态逐条对应上文原 GUI 条目（「可以复现的缺陷」与「GUI 上不方便」两张表），原报告文字未改；状态仅按本轮截图或套件读数标注。

| 原条目 | 本轮可核读数 | 状态 |
| --- | --- | --- |
| 外部单聊早期取消后仍处于忙状态 | 真实外部 GPTSOL 新会话首轮生成中在 GUI 点停止，原会话随即成功续发；受控外部取消与历史回归 12/12。 | 通过（GUI + 12/12） |
| 外部工具历史丢失参数 | 12 个唯一调用 ID；有参调用在实时、刷新后、SQLite 中均为实际路径；真无参显示 `（无输入参数）`，旧记录缺参显示 `参数信息不可用…`；会话 15 行，活动投影 24 条去重 12；外部取消与历史回归 12/12。 | 通过 |
| 外部单聊本轮结束与历史重开顺序相反 | 答复在上、执行过程一行默认收起；刷新前后均为 12 次调用 / 3 失败。[现场](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/file-done.png) | 通过 |
| 中文文件搜得到，直接读不到 | 隔离 `stage/sidecar.dll` 上 Unicode 专项 42 断言 / 3 用例 + 真实 旧核心 桥 3 用例全过，中文原路径可回读 BLUE-314；工程根 DLL 仍被现有进程锁定，未替换（新库在 `sidecar/build/windows/Debug/sidecar.dll`，退出核心后可跑 `scripts/sync_sidecar_dll.ps1` 同步）。 | 通过（隔离新库） |
| 外部浏览器工具漏「看页面」入口 | 内置 KIWI-570、外部 LEMON-432 各 4 步；外部四张卡均有「看页面」入口，两种运行时的面板都实际显示 1280px 宽截图；活动投影 8 条 / 4 个唯一活动。[内置](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/localbr-browser.png) · [外部](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/br-browser.png) | 通过 |
| Web 卡片忽略已落库的结构化搜索和编辑结果 | 结构化结果与 9 次回放回归 2/2 通过。 | 通过 |
| 连续工具调用 | 一轮 12 次调用收成答复下方一行 `执行过程 12 次调用 3 失败`，默认收起；展开逐项可见；9 次回放回归 2/2。Edge 受控事件中折叠行只一处 `正在执行：run_command` / `1 次调用`，组外无「正在生成」；等待答复才显示 `正在生成答复`；退出码到达后失败 0→1。[运行中现场](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/running-command.png) | 通过 |
| 工具失败与程序失败 | `exit 7` 重开会话：摘要 `1 次调用 / 1 失败`，卡片 `失败` / `退出码 7`，可见正文无 stdout/stderr 的 0 字节 spill 路径；命令状态回归 2/2。[现场](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/neg-verified.png) | 通过 |
| 核对群成员工作 | 成员私有视图显示 `mcp:aliasagent/read_file`、参数 `交卷.txt`、解包结果 `GRAPE-926`；公开区仅 `GRAPE-926`；SQLite 3 行（public user / private-to-author assistant 含 1 工具 / public assistant 无工具）。[成员视图](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/group-private.png) · [公开区](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/group-public.png) | 通过 |
| 等待时想叫停 | 同首条：GUI 停止后原会话立即续发。 | 通过（GUI 路径） |
| 展开后的信息密度 | MCP 文本默认解包并可 `查看原始响应`；内置 `read_image` 识别 64×64 单色图并成功放大。[现场](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/evidence/img-verified.png) | 通过 |

完整读数与证据见 [verification.md](../openspec/changes/archive/2026-12-05-improve-chat-tool-experience/verification.md)。

群聊复测时，第一次直接点名（关闭自发反应、只选 speaker、无 `@`）时提示词要求 `group_react` 被拒：该轮是定向普通轮，不是反应轮，按规格不注入 `group_react`，属正常；随后按定向普通轮公开回复完成交卷。

中文路径条目的本轮复核：现有根 DLL 上，内置 glob_file 与 grep_file 正确返回「笔记.txt」，list_dir 显示「??.txt」，read_file 原样接收中文路径报文件不存在，使用 8.3 短名能读到 BLUE-314。这个结果确认了搜到文件后无法直接回读，也把失效步骤与上方既有报告的另一种乱码表现区分开来。

> 2026-12-05 复测补充：同一中文路径链在新构建的隔离 `stage/sidecar.dll` 上已通过（42 断言 / 3 用例 + 真实 旧核心 桥 3 用例）；工程根 `sidecar.dll` 仍被使用者现有进程占用，本轮未替换，上面这段根 DLL 旧读数原样保留。

## 2026-12-06 · 混合群指定与更换群主的开发版 GUI 实测

使用开发版现有的 `general`（magpie 网关，DeepSeek Flash）和 `GPTSOL`（本地 Codex）。发言人留空，消息不使用强制 @。两次对照都核对了群主实际路由、成员工具记录和公开发言。

| 场景 | 观察 |
| --- | --- |
| 普通网关群主调度三人群 | 调度员选中计算员（Codex）和复核员（网关）。前者执行 PowerShell 得到 20,126，后者执行 Python 得到商 347、余 0。两人的发言归属正确。 |
| 已发过言的 Codex 成员升为群主 | 徽标立即变更，重开后仍为新群主。第一条任务等待超过两分钟，重试另一条更简单的任务又等待超过一分钟；两次只显示该成员「正在反应」，均未观察到选人或新的成员发言。通过 GUI 取消后链停止。 |
| 新群从首轮起指定 Codex 群主 | 主持人成功选中网关核算员，成员详情可见真实 `run_command`，公开结果为 15,531，链正常结束。 |

**已定位：Codex 成员升任群主后，既有会话可调用的工具目录缺少 `group_route`。** 两次失败轮的原生会话记录都有主持人指令、实际成员名单和用户任务。第一轮的可见回复明确表示会安排计算与复核。随后在实际工具目录按 `group_route` 查询返回 `[]`，直接调用并传入「调度员」「复核员」返回 `TypeError: tools.mcp__aliasagent__group_route is not a function`。两轮分别收到 24、14 次收尾提醒，合计 4 次直接调用都在 Codex 一侧报方法不存在。对照群从第一轮即指定 Codex 群主，核心收到两次真实交卷，第一次选中「核算员」，第二次正常收尾。两个场景都出现过 thread/resume 的指令覆盖告警，该告警不能单独解释差异。

核心在处理工具发现请求时按数据库里的现任群主列出 `group_route`，群主轮的主持指令另随本轮输入发出。换群主会更新组记录，已有成员的 App Server 连接则可以继续复用。当前换任流程没有保证角色变化同步到 Codex 实际使用的工具目录。证据可确认工具在客户端缺失；未跟踪到 Codex 内部具体哪层保留了旧目录。修复应保证新群主首轮能调用、原群主失去路由权限，并保留各自原有会话；工具缺失时应报告具体原因。开发版保留会话「验收 · 三人混合群换群主」与「验收 · Codex 首轮任群主」。

**修复复验（2026-12-06）。** 本机 Codex CLI 在活跃线程上重新加载 MCP 配置后仍返回旧工具目录。现在成员角色变化时会重启该成员的 App Server，用原 thread ID 恢复，再检查客户端的实际工具目录。开发版三人群中，已执行过两条命令的 Codex 升任后首轮成功交卷，选中的网关成员实际计算并公开回复 4731。交还群主后，同一 Codex 成员记得先前的商为 41，并执行命令得到 43。两个复验群均保留在开发版。[验收记录与截图](../openspec/changes/archive/2026-12-06-show-group-member-tool-activity/acceptance.md)

**已复现：群公开发言中的 Markdown 链接不能点击。** 计算员发出的「计算记录」以原始 Markdown 与完整路径显示，该气泡没有链接元素，加粗标记也按原文显示。`web/src/group/GroupView.tsx` 的公开消息气泡直接渲染纯文本。

**开发版复验（2026-12-07）。** 网关与 Codex 的无图群发言现在使用同一个 Markdown 渲染器。带标题的新闻来源和本地文件均显示短标签，文件引用可在群聊右侧打开。复验覆盖成员视图和重开的历史消息。[群聊实测截图](../openspec/changes/archive/2026-12-07-add-chat-reference-preview/evidence/4.2-group-markdown.png)

## 2026-12-26 · 自定义多模型网关上强制 `max_tokens` 的模型压缩调用返回 HTTP 400

- **现象**：在本地 `magpie` 网关（`http://127.0.0.1:3425`）上使用 `kimi/kimi-for-coding-highspeed` 时，普通对话与工具调用正常（请求携带 `max_tokens: 32768`），但全部压缩调用（`seam` / `l1`）均返回 `HTTP 400: Kimi Code: Invalid request Error (invalid_request_error)`，随后触发 `summary_inputs` 重试上限导致 0 摘要落库及多轮 `rejected`。
- **原件定位**：开发版原群「阶段A·真实二级压缩与重启复用」`f3765619-e220-4326-90b4-8d981a6488b7`，成员 `ba3edb51-d5fd-41b9-9f94-8e0ec4538486`，`seq=20586/20588`（`l1`）、`seq=20655/20657`（`seam`，请求体省略 `max_tokens`）。
- **根因**：`rust/core-host/src/native/chat/model.rs` 的 `needs_output_limit` 仅在 `base_url` 为空或域名为 `api.anthropic.com` 时为 `summary = true` 请求提供动态 `requestedMaxTokens`，未覆盖通过本地/自定义多模型代理访问严格遵循 Anthropic `/v1/messages`（`max_tokens` 必填）的上游模型（如 Kimi Code）。同网关上的 `deepseek/deepseek-flash` 允许省略 `max_tokens`，不受影响。
- **期望方向**：按上游/协议或首次 400 反馈识别必须携带动态 `max_tokens` 的摘要端点（仍不引入压缩设计常量，使用模型目录/剩余窗口动态上限）。

