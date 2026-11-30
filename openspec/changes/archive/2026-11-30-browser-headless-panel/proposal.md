## Why

浏览器工具现在是 headed（`headless=False`）外置窗口，为了让用户看见而背了一整族窗口放置/DPI/遮挡/重钉机制（`compute_window_bounds`、`_apply_window_bounds`、`_recheck_window_bounds`、`real_window_rect`、DPI awareness 全家），台账第 1–5、7–9、17–19 条是这一族踩出来的坑（**#16「App 间歇白屏冻结」与 #6 空计数器不属此族，headless 不溶解，见 design D1/D6**）。而 headed 路线的 live 真实桌面验证从未通过：用户目击白屏卡死、`browser_available` probe 超时（白屏缺陷条在 `TODO.md`；`Docs/known-bugs.md` 无此条）。用户已拍板（2026-11-28 explore）：「暂时不用我上手操作，甚至不用我看见，可以做成一个我点击后才会打开的小窗」——可见性从默认降级为可选。前端 web 化第一次提供了应用内宿主表面，当年 browser-tool spec 把 in-app page display 划为 out-of-scope 的前提已变。现在做：headless 整体溶解放置问题类（减法），按需小窗补回可选可见性（加法），并顺带把 live 验证修好。

## What Changes

- **Headless 翻转（减法核心）**：worker `BrowserHost.launch` 的 `headless=False` → `True`；删除整族窗口放置/DPI/遮挡/重钉机制与 `--app-rect` 传递（C++ `app_window_rect()` 一并删）；被删机制的验证探针 `tools/verify_worker_rect_drift.py`（import 期即调放置族函数）随族退役。navigate/click/type/snapshot、follow-new-tab（设计甲）、download/permission 拒绝、dead/reopen watchdog、per-call record、stats、单进程多 context 全部保留。模型侧契约不变（仍拿文本 snapshot）。
- **stay-hidden 升级为结构性保证**：headless 根本没有 OS 窗口，「不弹窗/不遮挡」结构上不可能；bring-to-front 源码扫描守卫保留并加 **`BrowserHost.launch` 作用域**的 `headless=True` 断言（改回 False 即红；probe 分支本有 headless=True，断言须限定 launch 而非全文件子串）。
- **新增截图通道（按 handle 路由、不隐式开会话）**：worker 加 `screenshot` 命令（`page.screenshot(type='jpeg', full_page=False)` 回 base64）；C++ 加 `browser_screenshot` export（路由/锁/代次镜像 `browser_snapshot`，但**无存活会话直接可归因报错、不 auto-open 空白会话**）；Dart 加 `browserScreenshot` FFI 与管理 RPC `browser.screenshot`（进 `kCoreRpcMethodNames`）。**路由按 handle**：RPC 入参 `{sessionId, groupId?, memberId?, quality?, maxWidth?}`，核心构造 handle（群成员 `memberHandle(groupId,memberId)`，单聊 `sessionId`）——浏览器 ctx name 是 handle 不是 sessionId（群成员 sessionId=组id，按它路由会截到组 ctx 空白页）。截图质量/宽上限/刷新间隔做配置键**含合法范围**（quality 1–100 JPEG 硬限），不写魔数；`full_page=False` 只截视口须对用户披露。
- **应用内按需浮窗**：web `browser_*` 工具卡加「看页面」按钮（工具卡 model 带 `sessionId`+`groupId`+`memberId`），点击开应用内浮动面板（不是 OS 小窗），轮询 `browser.screenshot` 显示图像；关掉停拉、浏览器后台继续跑。不做接管/输入转发；screencast 实时帧、会话级常驻指示器、OS 小窗留作后续可选升级。
- **关窗 watchdog → 进程 watchdog**：headed 时代靠检测用户关窗触发重开；headless 无窗可关，改为检测浏览器进程/会话死亡。用户接管 divergence 信号 REMOVE（不上手操作，无手动导航可言）；配套清理 `agent.dart` 读 divergent/note 的死代码分支。
- **live 验证重做**：现有 `browser_live_test.dart` 是 Flutter 窗口版，自句柄化后 `setCurrentWorkspace` 报 "no current session" 根本没真跑过；改走无头核心（`agent.send` RPC 驱动真模型真 sidecar，读 `sidecar.log` 的 `browser-record` 通道验收），无窗、走真实产品路径。视觉验收新增 `live-test-visual-acceptance` delta（页面截图证据，不声称满足窗口版规范）。headless 化后重跑 live 关闭白屏缺陷条（**诚实口径：溶解 headed 浏览器白屏问题类，不声称 App 间歇冻结已修——未复现≠已修复**）。孤儿进程可靠清理（`in_job=false` 那半）仍在范围。
- **BREAKING（行为变更，非接口）**：浏览器工具不再产生用户可见的 OS 窗口；依赖「看见 headed 浏览器」的旧预期作废。工具名/参数/文本 snapshot 契约不变，模型无感。

## Capabilities

### New Capabilities

（无——截图与浮窗是对既有能力的扩展，不新建独立能力。）

### Modified Capabilities

- `browser-tool`: headed/user-visible → headless；删除窗口放置/DPI/遮挡/重钉相关 Requirement 与 Scenario；关窗 watchdog → 进程 watchdog；用户接管 divergence 信号 REMOVE；stay-hidden 变结构性保证；新增 worker `screenshot` 命令（按 handle 路由、不隐式开会话）与可观测记录。**Purpose 改写（去 user-visible/headed、把 in-app page display 移出 out-of-scope）无 delta 块载体，落一条归档同步时显式重写主 spec Purpose 的任务**（openspec delta 只同步 Requirements 块）。
- `web-core-shim`: 新增 `browser.screenshot` 管理 RPC（请求-响应，入参 `{sessionId, groupId?, memberId?, quality?, maxWidth?}`，核心构造 handle 路由到对应 context 的活跃页，回 base64 图像；无存活会话可归因报错；零新推送通道）。
- `web-chat-screen`: `browser_*` 工具卡新增「看页面」按钮与应用内浮动截图面板（工具卡带 sessionId+groupId+memberId、轮询、关窗停拉、不接管输入）。
- `user-documentation`: 同步浏览器工具用户文档（headless 默认、按需小窗操作、截图配置键含范围、只截视口等已知限制）。
- `live-test-visual-acceptance`: 视觉证据扩到无头核心 live——经 `browser.screenshot` 产页面截图（JPEG）存 `test/live_visual/` + 主循环读图；窗口版（`-d windows` + RepaintBoundary Flutter 场景）条款保留不动。

## Impact

- **代码**：`scripts/browser_worker.py`（headless 翻转 + 删放置族 + 加 screenshot）、`sidecar/src/browser.cpp`/`browser.h`（删 `app_window_rect` + 加 `browser_screenshot`，不隐式 open）、`lib/services/sidecar_bridge.dart`（加 `browserScreenshot` FFI）、`lib/core/headless_core.dart`（加 `browser.screenshot` RPC + 核心构造 memberHandle）、`lib/models/*` 配置（截图配置键含范围）、`lib/services/agent.dart`（清 divergent/note 死代码分支）、`web/src/components/ToolCard.tsx` 与浮窗组件、`web/src/chat/model.ts`（工具卡带 sessionId+groupId+memberId）；退役 `tools/verify_worker_rect_drift.py` 及其 `.out.*.txt`。
- **测试**：`sidecar/test/browser_test.cpp`、`test/integration/browser_worker_test.dart`（源码扫描守卫加 launch 作用域 headless 断言、删放置族用例）、`web` vitest + puppeteer（浮窗/按钮）、`integration_test` 无头核心 live 用例（重做）。
- **文档**：`Docs/user-guide/` 浏览器相关 + configuration.md 截图键表（含范围）、`TODO.md`（白屏条按诚实口径关闭）、`Docs/RoadMap.md`（候选转已实现）；归档同步时重写 `openspec/specs/browser-tool/spec.md` 的 Purpose。
- **依赖**：不新增 npm / NuGet / Dart / Python 依赖（Playwright `page.screenshot` 已在；其参数形态本地 Docs 无记载，标待 spike 验证）。
- **不动**：Dart 核心业务（Agent/压缩/技能/spill/配置/DB）、C++ 模型网关、分页读路径、整轮聚合写库、模型 replay。probe 超时机制已缓解（60s + 重试 + 缓存成功），本 change 不重做探针，仅评估稳定性。**既有缺陷不扩范围**：snapshot 12000 静默截断、等待界/probe 等阻挡数不可配——另案，本 change 不重新背书为合理。