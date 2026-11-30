## Context

浏览器工具（`browser_navigate`/`click`/`type`/`snapshot`）由 `scripts/browser_worker.py`（Playwright 持久 stdin/stdout JSON-line worker）驱动，C++ `sidecar/src/browser.cpp` 管 worker 生命周期（lifecycle lock → cmd lock、代次 generation、dead/reopen），Dart `sidecar_bridge.dart` 经 FFI 按 **handle** 路由。当前 `BrowserHost.launch` 用 `headless=False`，为「用户可见」背了一整族窗口几何机制：`compute_window_bounds`/`_placement_launch_args`（启动放置）、`_apply_window_bounds`/`_recheck_window_bounds`/`reconcile_window_bounds`（CDP 钉边界 + 漂移重钉）、`real_window_rect`/`child_process_pids`（OS 矩形实测）、`_make_dpi_aware`/`_get_dpi_scale`/`_to_logical`/`_get_work_area*`（物理/逻辑像素换算）、`_APP_RECT`/`--app-rect`（C++ `app_window_rect()` 传 app 窗口矩形）。台账第 1–5、7–9、17–19 条是这一族踩出来的坑（混单位、Chromium 逻辑像素、CDP 回读不可信、孙进程找窗、DPI 虚拟化、漂移瞬态、重钉上限）。**注意台账 #16 不属此族**：它是「App 间歇白屏冻结」的复现方法学失败（根因未定、用户裁定「未复现≠已修复」、明确与「Edge 遮挡」切分），headless 不溶解它；#6 是空计数器证据教训， likewise 不被溶解。

**路由键位（对抗验证 C1 纠正，已核代码）**：浏览器 ctx name = `Agent.handle`，**不是 sessionId**。单聊 `handle == sessionId`（`agent.dart` 构造 `handle = handle ?? sessionId`）；群成员 `handle == GroupMember.memberHandle(groupId, memberId) == '$groupId::$memberId'`（`group_member.dart` 明写「组会话 id 是 DB 作用域、成员句柄是实例作用域，两者不能兼任」），`agent_factory.dart createMember` 用 `sessionId: group.id, handle: context.handle`。`agent.dart` 的 `ensureContext(handle)` 与 `browserSnapshot(handle,…)` 都用 handle。成员事件 payload（`headless_core.dart callbacksForMember`）`sessionId=组id` + 另带 `groupId`/`memberId`，**handle 不进 payload**。产品里**不存在「成员会话 id」这个标识符**。

headed 路线的 live 真实桌面验证从未通过：用户目击白屏卡死；`browser_available` 一次性 probe 在负载下超时（已缓解：`AVAILABLE_TIMEOUT_SEC=60` + `AVAILABLE_PROBE_ATTEMPTS=2` + 只缓存成功 + worker 侧 `PROBE_LAUNCH_TIMEOUT_SEC=25`/`PROBE_ATTEMPTS=2`）。更深的坑：现有 `integration_test/browser_live_test.dart` 是 Flutter 窗口版，自句柄化后 `pumpWidget` 再 `chatState.setCurrentWorkspace` 报 "no current session"（`Docs/known-bugs.md` 已记），根本没真跑过。产品 GUI 已 web 化（路线 C），核心是 `dart run bin/alias_agent_core.dart`（C# 壳拉起），Flutter 窗口仅是历史 live harness。**白屏缺陷条在 `TODO.md`，不在 `known-bugs.md`**（后者无此条）。

约束：CLAUDE.md 禁魔数（上下限须有出处或做成配置项 + 范围）、禁改验收标准、代码先有任务、tasks 序号=执行顺序、新功能必须有能失败的测试、面向用户文档同 change 同步、归档先同步 delta spec。本产品零审批全权限。

## Goals / Non-Goals

**Goals:**
- 浏览器默认全隐 headless，无 OS 窗口；放置/DPI/遮挡/重钉问题类被结构性溶解（删机制，不是修机制）。
- 可选可见性：点 `browser_*` 工具卡按钮开应用内浮窗，轮询截图看当前页；关掉停拉、浏览器后台继续。
- 模型侧契约不变（仍文本 snapshot，工具名/参数不变）。
- live 验证修好并真跑：无头核心驱动真模型真 sidecar，关闭白屏缺陷条（诚实口径，见 D6）。
- 孤儿进程可靠清理。

**Non-Goals:**
- 不做用户接管/输入转发（不上手操作）。
- 不做 screencast 实时帧推送、会话级常驻指示器、OS 小窗（留后续可选升级）。
- 不重做 `browser_available` 探针机制（已缓解，仅评估稳定性）；probe 超时的 C++ subprocess 包装根因另案。
- 不改 Dart 核心业务、C++ 模型网关、分页读/整轮聚合写库/模型 replay。
- 不新增任何 npm/NuGet/Dart/Python 依赖。
- 不做 OCR（沿用原 Non-Goal）。
- **不修既有缺陷**（非本 change 新引入，另案）：`MAX_SNAPSHOT_CHARS=12000` 的静默截断（truncated 标志被 `agent.dart` 丢弃、无标记/略去量/取回路径）、`NEW_TAB_WAIT_SEC=5`/`NEW_PAGE_WAIT_SEC=1`/probe 60s 等阻挡数不可配。本 change 不重新背书它们为「合理」，如实记为既有缺口（建议另记 known-bugs）。

## Decisions

### D1 — headless 翻转 + 整族删除，而非修 headed 放置
`BrowserHost.launch` 的 `headless=False` → `True`，删除 Context 里列的全部窗口几何机制与 `--app-rect`（C++ `app_window_rect()` 一并删），navigate/click/type 里三处 `_recheck_window_bounds` 调用点删掉。
- **为什么**：headless 没有 OS 窗口，「放置/遮挡/DPI/漂移」整个问题类不存在了——减法溶解，不是把每个坑再修一遍。
- **台账枚举（对抗验证 C2 纠正）**：被结构性溶解的是**放置族本体问题类（台账 1–5、7–9、17–19）**。**#16（App 间歇白屏冻结）不在内**——其「何时可重新考虑」前提是「用户侧现场 + 产品内常驻记录」，不是 headed 窗口；headless 既不满足也不使其消失，仍按 D6 三证据关闭、且守「未复现≠已修复」。**#6（raise_count 空计数器）教训保留**（空计数器不能当证据），其「何时可重新考虑」前提是「给它加真实写入方」，亦非 headed 窗口。#9 的孙进程拓扑事实 headless 下仍在（D7 孤儿清理仍引它），溶解的只是其「找窗口/OS rect not measurable」失败面。
- **替代方案（否决）**：保留 headed + 继续修放置。台账已证伪这一族修法反复踩坑，且 live 白屏从未通过；用户已明确不要看见。
- **保留**：navigate/click/type/snapshot 逻辑、follow-new-tab（设计甲）、download/permission 拒绝（`grant_permissions([])` + `download.cancel()`）、dead/reopen watchdog、per-call record、stats、单进程多 BrowserContext。这些与放置族代码零耦合（stats 走独立的 `_descendant_processes`，record 无矩形字段，watchdog 本就 `is_connected()`）。
- **被删机制的验证探针处置**：`tools/verify_worker_rect_drift.py` 在 import 期就调放置族函数（`_make_dpi_aware`/`compute_window_bounds`/`_to_logical`/`_get_dpi_scale`），删族后 import 即崩。它不在 flutter test 套件内（坏了不会红）。**随放置族一并退役**（删脚本 + 其两份 `.out.*.txt` 实测输出），台账 #17 对它的引用改为历史留痕。落任务。
  - **apply 记录（任务 2.3）**：脚本与本文件已删除；`Docs/rejected-approaches.md` #17 的「证据」列仍写着该脚本路径——本次 apply 的写域被限定在本 change 目录与产品/测试代码内，未改该文件；归档时可顺手把那一格标注为「脚本已随 browser-headless-panel 退役」。
- **守卫**：`test/integration/browser_worker_test.dart` 的 bring-to-front 源码扫描保留；新增断言 **`BrowserHost.launch` 作用域** `headless=True`（把 launch 改回 False 即红；注意 probe 分支本就有 headless=True，断言必须限定到 launch 而非全文件子串，否则改回 False 仍绿）。放置族旧单元用例随机制删除而移除（spec delta REMOVED 授权，非删失败测试凑绿）。

### D2 — 截图按 handle 路由（复用 memberHandle），且不隐式开会话
新增 worker `screenshot` 命令、C++ `browser_screenshot(handle, request_json)` export、Dart `browserScreenshot(handle, requestJson)`、管理 RPC `browser.screenshot`。
- **路由键位（对抗验证 C1 纠正）**：截图必须按 **handle** 路由，不是 sessionId。RPC 入参 `{sessionId, groupId?, memberId?, quality?, maxWidth?}`；**核心**构造 handle：`groupId`+`memberId` 齐全 ⇒ `handle = GroupMember.memberHandle(groupId, memberId)`（复用既有函数，非发明新映射），否则 `handle = sessionId`（单聊）。再经 `sidecar.browserScreenshot(handle,…)`，与 browserSnapshot 同 FFI 路径（`_workerTool` isolate、handle 首参、Lease 设 thread_local current context、同一 lifecycle lock/generation）。web 工具卡 model 带 `sessionId` + `groupId` + `memberId`（群成员事件 payload 已有 groupId/memberId），按钮据此发 RPC。
- **为什么不按 sessionId**：群成员 sessionId=组id，组 ctx 由 `ensureGroupContext` 注册但正常流程从不跑浏览器操作；按 sessionId 路由会命中组 ctx 并（若 auto-open）静默开一张空白页，截不到任何成员的页。
- **不隐式开会话（对抗验证 C1 纠正）**：`browser_screenshot` **不能**走 `run_browser_op_locked` 的 `need_open` auto-open 分支（那是 browser_snapshot 的语义，会对已注册但从未开浏览器的 ctx 隐式 open 空白会话，与本 change spec「无存活会话→可归因错误、不隐式建会话」互斥）。实现：`browser_screenshot` 先查 `ctx.browser_state().has_session` + worker 存活 + 代次匹配；**无存活会话直接返回可归因错误**（dead:true / no-session），有会话才发 screenshot 命令。这是与 browser_snapshot 的**唯一语义差异**（路由/锁/代次仍镜像）。
- **替代方案（否决）**：① 截「最近活跃页」——群里截错成员；② 新推送通道——方向已定请求-响应轮询；③ 按 sessionId 路由——群场景截空白页（C1 反例）。

### D3 — 截图回 base64 内联，质量/宽上限/刷新做配置键（含范围）
worker `page.screenshot(type='jpeg', quality=..., full_page=False)` → base64 随 JSON 回；浮窗按配置间隔轮询。
- **为什么**：base64 内联最简单，复用 JSON-line 协议与 WS RPC，无临时文件清理；JPEG + 降采样把体积压在配置上限内。`type='jpeg'` 是枚举选择（非上下限魔数），固定 JPEG；**spec 措辞收紧为「quality/max_width/interval_ms 三键是配置键」，不把 image type 圈进配置键**（消除 delta↔design 缝隙）。
- **配置键 + 合法范围（禁魔数，对抗验证补）**：
  - `browser.screenshot.quality`：JPEG 质量，**范围 1–100（JPEG/Playwright 平台硬限）**，缺省 spike 实测（候选≈60）。
  - `browser.screenshot.max_width`：降采样宽上限，正整数；范围与缺省由 spike 实测的体积/清晰度折中定、落 configuration.md（候选≈1280，有既有 `PLACEMENT_NORMAL_W=1280` 锚点；上限取常见视口宽量级）。
  - `browser.screenshot.interval_ms`：浮窗轮询间隔，正整数；下限取预览级帧率倒数（避免锤 RPC）、缺省 spike 实测（候选≈1000ms），落 configuration.md。
  - 三键缺失/非法回落缺省；「非法」判据 = 超出上述范围。**这些候选起点不是写死验收数，最终值与范围以 spike 实测 + 配置表为准。**
- **视口省略披露**：`full_page=False` 只截视口（折叠线以下不截）。浮窗是预览级、非全页高清；**用户文档已知限制须写明「只截视口、非全页」**（对抗验证补，面向用户的省略披露）。
- **替代方案（否决）**：写临时文件回路径——多一套文件生命周期/清理。

### D4 — 应用内浮动面板，不是 OS 小窗
`ToolCard.tsx` 给 `browser_*` 卡加「看页面」按钮（仅浏览器工具）；点击开应用内浮动面板（React 组件，复用 panel/overlay 形态），轮询 `browser.screenshot` 显示 `<img src=data:...>`；关闭停轮询，浏览器后台继续。
- **为什么**：OS 小窗会把放置/DPI/遮挡问题类请回来；应用内面板由 web 布局管，无 OS 几何。
- **数据 plumbing**：工具卡 model 带 `sessionId` + `groupId` + `memberId`（群成员），按钮发 `{sessionId, groupId, memberId}`，核心构造 handle（D2）。
- **不做**：接管/输入转发、实时帧、常驻指示器（Non-Goal）。

### D5 — 关窗 watchdog → 进程 watchdog；用户接管 divergence REMOVE
headed 靠检测用户关窗触发 dead/reopen；headless 无窗可关，watchdog 改为检测浏览器进程/会话死亡（`browser.is_connected()` / worker 进程存活），dead:true 一次 + 显式重开语义保留（现 watchdog 本就是进程/代次级，关窗只是 headed 下进程死亡的一个诱因）。
- **divergence REMOVE**：`_expected_url`/`_expected_content_hash`/`_divergence_note`/`_mark_expected` 的用途是「用户手动导航/编辑后知会 AI 重读」。headless 无可见窗口、不上手，用户接管结构上不可能 → 删除。**保留**「行动前重读实时 snapshot」（独立健壮性）。
- **措辞诚实（对抗验证纠正）**：原 spec 检测子句是 "detect URL/content divergence (e.g. the user navigated away)"，比「仅 manual」宽（归档 task 9.6 为内容分叉加了 `_content_hash`，docstring 含 "JS mutation"）。但 headless 下唯一非冗余触发（用户接管）结构上不可能；页面 JS 自变的当前 url+内容已随 live snapshot 返回，note 属冗余劝告（且无用户时归因「user may have navigated」是假归因，台账 7.3 有同类误报前科）。故 REMOVE 不丢必要行为。
- **死代码清理（对抗验证补）**：删 divergence 后 `agent.dart::_postProcessToolResult` 读 `parsed['divergent']/note` 的分支成无害死代码（恒空串）。落任务清理该分支（属本 change 引入的死代码，非既有）。
- **替代方案（否决）**：保留 divergence 当「JS 自身变化检测」——改变其语义且重读 snapshot 已覆盖。

### D6 — live 验证改走无头核心；视觉验收与白屏关闭的诚实口径
新 live 用例经无头核心 `agent.send` RPC 驱动真模型真 sidecar 跑多步浏览，读 `sidecar.log` 的 `browser-record:` 通道验收（多步、内容识别反幻觉、stay-hidden）。
- **为什么**：Flutter 窗口 harness 自句柄化后已坏；无头核心是真实产品路径；无窗更干净；browser-record 通道与 harness 无关（在 worker+C++ 内产生），现有验收逻辑可移植（finalText 取代 ChatScreenState.finalAssistantReply）。
- **视觉验收（对抗验证纠正）**：`live-test-visual-acceptance` 主 spec 管辖**窗口版 live**（`-d windows` + `RepaintBoundary.toImage()` 截 Flutter 场景），无头核心 live 不在其字面范围，页面截图**不满足**它。本 change **新增该能力的 delta**：把视觉证据扩到无头核心 live——经 `browser.screenshot` 通道产**页面截图（JPEG）**存 `test/live_visual/`，主循环 `read_image` 读图（read_image 支持 JPEG）。不再声称「满足窗口版规范」。
- **白屏关闭诚实口径（对抗验证 C2 纠正）**：白屏缺陷条在 `TODO.md`（非 known-bugs.md）。关闭判据三项：headless live 真跑通过 + 页面截图视觉验收 + 无孤儿进程残留。**但守归档用户裁定「未复现≠已修复」**：headless 溶解的是 headed 浏览器白屏问题类；App 自身间歇冻结（台账 #16）根因未定，live 通过**不证明**它已消除。关闭措辞限定为「headed 浏览器白屏问题类随 headless 溶解、live 重验通过」，不声称「App 冻结已修」。
- **替代方案（否决）**：修 Flutter 窗口 live harness——维护已废弃界面。

### D7 — 孤儿进程可靠清理（in_job=false 那半）
headless 仍起 Edge 进程。`AssignProcessToJobObject` 在宿主已在 job 内时失败（`in_job=false`）→ `TerminateJobObject` 无效 → 孤儿风险。加强进程树清理：worker 退出/被杀时可靠回收 Edge 子/孙进程（台账 #9 孙进程拓扑）；进程 watchdog 检测死亡。验收：live 跑完无残留 msedge 子进程。

### D8 — probe 稳定性仅评估，不重做
探针本就 headless，已缓解。本 change 不重做；headless live 重跑时观察 probe 是否仍超时，足够则不动，不足另案小修。

## Risks / Trade-offs

- **[headless 反爬差异]** 某些站点 headless 下行为不同 → **headless 判别 spike 先行**：拿用户实际站点验 navigate/click/type/snapshot/screenshot **以及 download/permission 拒绝、follow-new-tab**（对抗验证补：denial/follow-tab 在 headless 下是否不变属外部事实，spike 须覆盖，不只 navigate/click/snapshot/screenshot）。spike 不过就停报，不硬翻。
- **[截图路由串 context]** 按 handle 路由 + 核心构造 memberHandle → 专项测试「两成员各自截图不串」「按 sessionId（组id）路由被拒/不截空白页」。
- **[base64 体积过 WS]** JPEG + max_width 降采样 + quality 配置上限；浮窗预览级。
- **[删放置族牵动旧测试/探针]** 旧单元用例随机制删除（spec 授权）；`verify_worker_rect_drift.py` 一并退役（D1）。
- **[live harness 移植]** 验收逻辑从 Flutter ToolCallCard 改为 browser-record 通道 + finalText。
- **[Trade-off] 可见性默认→可选**：用户默认看不见（正是用户要的）；失去 headed 直观体验，换问题类溶解 + 稳定。

## Migration Plan

- 单 change，无 DB schema 变更；截图配置键 additive（缺席=缺省）。
- 任务序（对抗验证 C8 纠正执行序）：headless spike → worker 翻转/删放置族（含探针退役）→ **worker 截图命令** → **C++ 删减/截图 export/测试**（截图测试依赖 worker 截图命令先在）→ Dart 桥/配置/RPC → web 浮窗 → 孤儿清理 → live 重验 → 文档/spec 同步（含归档时重写 browser-tool Purpose）。
- 回退：整批 revert。无数据迁移。
- 验证分层：C++ ctest、worker 单元/集成（源码扫描 + launch 作用域 headless 断言）、web vitest + puppeteer、无头核心 live（真模型 + 页面截图视觉验收）。DLL 先 sync 再全量 VM 测试。
- **归档同步提醒（任务 9.5，必须做）**：应用 Requirements delta 之外，**显式重写** `openspec/specs/browser-tool/spec.md` 的 `## Purpose` —— 去掉 user-visible/headed 描述、把 in-app page display 移出 out-of-scope。openspec delta 只同步 `## ADDED/MODIFIED/REMOVED Requirements` 块，没有 Purpose 载体；不重写会留下 Purpose ↔ Requirements 自相矛盾。

## Open Questions

- **已回填（任务 1.1 spike，2026-11-29，全程 headless 实测）**：无头判别通过。msedge
  `headless=True` 启动 384ms；全程用 EnumWindows 数浏览器后代进程的可见
  `Chrome_WidgetWin_1` 窗口 = **0**（结构上无 OS 窗口）。navigate/click/type/snapshot
  在真实站点可用：bing.com 在本机 302 到 **cn.bing.com**（首页 `innerText` 只有 23
  字符，但 `#sb_form_q` 可 fill；**可见的提交控件是 `#search_icon`——`#sb_form_go`
  存在但不可见，点击等待 20s 超时**，live 用例必须按此给模型选择器提示）；代表性站点
  python.org navigate + snapshot（3901 字符）+ 原地链接点击 → `/downloads/`（20572
  字符）均正常。
- **已回填（1.1）**：`page.screenshot(type='jpeg', quality=..., full_page=False)` 参数
  形态成立——返回 `ffd8` JPEG、尺寸 = 视口（实测默认视口 **1280x720**）；结果页字节数
  q30/q60/q90 = 48.8KB/84.4KB/206.7KB；PIL 降采样到 960/640/320 宽 =
  49.5KB/23.7KB/7.6KB。`full_page=True` 也被接受（1300x1440, 112KB），产品只用视口。
  **据此定缺省：quality=60、max_width=1280（= Playwright 默认视口宽，默认不降采样）、
  interval_ms=1000**；合法范围：quality 1–100（JPEG 硬限）；max_width = 正整数（≥1，
  大于视口宽即不降采样）；interval_ms ≥250（4 帧/秒的预览下限，spike 取舍）。
- **已回填（1.1）**：download 拒绝 / permission 拒绝 / follow-new-tab 在 headless 下
  不变——`<a download>`（data: 与真实 HTTP `Content-Disposition` 两种）都触发 download
  事件，`cancel()` 后 `failure()=='canceled'` 且无文件落盘；https 安全上下文下
  `grant_permissions([])` 使 notifications/geolocation 的 permission state 都是
  `denied`；`target=_blank` 点击与 `setTimeout(1500ms)` 后的 `window.open` 都产生 page
  事件（后者从 click 返回到 page 事件实测 1527ms，落在 5s 上界内）且新页可 snapshot。
- **已回填（apply 实测，任务 5.5/5.6/4.3/6.5）**：群成员 handle 路由专项实测通过——
  单测 `browserScreenshotHandle`：`{groupId:G, memberId:m1}` → `G::m1`（与
  `GroupMember.memberHandle` 同一函数）、缺身份 → `sessionId`；集成测试（真 WS + 假
  sidecar）：两成员分别收到 `G::m1`/`G::m2` 且响应 `image`/`url` 互不串，**按组 id
  （无 groupId/memberId）路由到 `G` 时 sidecar 回 `no_session`、核心转成可归因
  `-32603`（handle "G"）而不是空白页**；C++ 测试：两个 context 各自截图不串、从未开过
  会话的 ctx 回 `no_session` 且 `has_session` 保持 false（证明没有隐式 open），对照组
  `browser_snapshot` 仍会显式开会话；web e2e：群成员卡的浮窗请求参数实测为
  `{sessionId:"g-1", groupId:"g-1", memberId:"m1"}`。