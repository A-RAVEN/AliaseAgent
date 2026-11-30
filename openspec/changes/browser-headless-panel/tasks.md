## 1. Headless 判别 spike（先行，唯一外部风险）

- [x] 1.1 用临时无头探针（`headless=True`，不改产品代码）拿用户实际站点验 navigate/click/type/snapshot/**screenshot**，**以及 download 拒绝 / permission 拒绝 / follow-new-tab（设计甲）在 headless 下是否不变**（对抗验证补充：denial 与 follow-tab 的外部行为在 headless 下属未验证，必须实测覆盖）；记录反爬/渲染差异；`page.screenshot(type='jpeg', quality=..., full_page=False)` 参数形态一并实测（本地 Docs 无 Playwright 记载，标待验证项以此实测回填）。结论回填 `design.md` Open Questions。spike 不过（关键站点 headless 下不可用）就停下来报阻塞，不硬翻。探针无 OS 窗口。

## 2. Worker（Python）headless 翻转 + 减法

- [x] 2.1 `scripts/browser_worker.py` `BrowserHost.launch` 的 `headless=False` → `True`；删 `_placement_launch_args()` 调用与 launch `args`。
- [x] 2.2 删窗口几何机制族：`compute_window_bounds`/`_placement_launch_args`/`_apply_window_bounds`/`_recheck_window_bounds`/`reconcile_window_bounds`/`real_window_rect`/`classify_rect_check`/`plan_rect_check`/`describe_repin_outcome`/`os_rect_mismatch`/DPI helpers（`_make_dpi_aware`/`_get_dpi_scale`/`_to_logical`/`_get_work_area*`/`_coord_space_label`）/`_APP_RECT`/`_parse_app_rect`/`PLACEMENT_*` 常量；删 navigate/click/type 里三处 `_recheck_window_bounds` 调用点。`child_process_pids` 若仅服务 real_window_rect 则删；`_descendant_processes`/`_browser_process_pid`/`_process_image_name` 保留（stats 与孤儿清理仍需）。
- [x] 2.3 退役被删机制的验证探针 `tools/verify_worker_rect_drift.py`（import 期即调放置族函数，删族后必崩且不在测试套件内、坏了不会红）及其两份 `.out.*.txt` 实测输出；台账 #17 对该脚本的引用改为历史留痕。
- [x] 2.4 删用户接管 divergence：`_expected_url`/`_expected_content_hash`/`_divergence_note`/`_mark_expected` 及 navigate/click/type/snapshot 里的调用点；保留「行动前重读实时 snapshot」。
- [x] 2.5 关窗 watchdog → 进程 watchdog：`_ensure_ready` 的死亡检测基于 `browser.is_connected()`/worker 进程存活；`dead:true` 一次 + 显式重开语义不变；`_page.is_closed()` → `new_page()` 恢复保留。
- [x] 2.6 `_emit_record` 删 `divergent` 字段；保留 raise_count/popup_closed/browser_opened/adopted_tabs/download_denied/permission_denied/tabs/expected_new_tab_unfulfilled。
- [x] 2.7 更新 `test/integration/browser_worker_test.dart`：移除放置族用例（compute_window_bounds/reconcile_window_bounds/os_rect_mismatch/DPI 回退/real_window_rect 等，**这些机制已被本 change spec delta REMOVED，属授权删除，不是删失败测试凑绿**）；保留 follow-tab/denial/watchdog/record 用例；bring-to-front 源码扫描保留；**新增 `BrowserHost.launch` 作用域的 `headless=True` 断言**——断言必须限定到 launch 调用点而非全文件子串（probe 分支本有 `headless=True`，全文件子串在 launch 改回 False 时仍绿，达不到「必须红」）。【test/integration】

## 3. Worker 截图命令（先于 C++ 测试，C8 执行序纠正）

- [x] 3.1 `browser_worker.py` 加 `screenshot` 命令：取 `sessions[ctx]` 活跃页 `page.screenshot(type='jpeg', quality=..., full_page=False)`，按 `maxWidth` 降采样，回 base64 + `mime/width/height/byteLength/url/title`；未知 ctx 走既有「unknown context - send open first」失败路径（不隐式建会话）。dispatch loop 注册 `screenshot`。
- [x] 3.2 截图参数从命令 JSON 读 `quality`/`maxWidth`（缺省由 Dart 侧配置传入）；`_emit_record` 加 screenshot 观测（command/ctx/ok/byteLength），base64 MUST NOT 进模型可见 snapshot。
- [x] 3.3 worker screenshot 用例：两 context 截图不串（各自截到各自页）、未知 ctx 失败、参数生效、record 不含图像数据。【test/integration】

## 4. C++ sidecar 减法 + 截图 export（依赖 §3 worker 命令已存在）

- [x] 4.1 `sidecar/src/browser.cpp` 删 `app_window_rect()` 与 `start_worker` 里 `--app-rect` argv 传递。
- [x] 4.2 新增 `browser_screenshot(const char* handle, const char* request_json)` export：路由/锁/代次镜像 `browser_snapshot`（`resolve_handle` → Lease → `run_browser_op` → ctx 注入），**但先查 `ctx.browser_state().has_session` + worker 存活 + 代次匹配——无存活浏览器会话直接返回可归因 `dead:true`/no-session 错误，绝不走 `need_open` auto-open 分支**（与 browser_snapshot 的唯一语义差异，spec delta「不隐式开会话」）。`browser.h` 加声明。
- [x] 4.3 `sidecar/test/browser_test.cpp`：加 `browser_screenshot` 路由用例（两 context 各自截图不串——此时 §3 worker 命令已存在，用例可真跑；无会话 ctx 报可归因 no-session 而非隐式 open 空白页）。（sidecar/test 本无 `app_window_rect` 用例，无可删——对抗验证纠正空指令。）【sidecar/test】
- [x] 4.4 `cmake --build sidecar/build/windows --config Debug` + `ctest --test-dir sidecar/build/windows -C Debug` 全绿。【sidecar/test】

## 5. Dart 桥 + 配置 + RPC

- [x] 5.1 `lib/services/sidecar_bridge.dart` 加 `browserScreenshot(handle, requestJson)`：lookup `browser_screenshot`、`_workerTool` case、抽象接口声明（镜像 browserSnapshot）。
- [x] 5.2 配置键 `browser.screenshot.quality`/`browser.screenshot.max_width`/`browser.screenshot.interval_ms` 进配置模型解析路径（`lib/models`），**含合法范围校验**（quality 1–100 JPEG 硬限；max_width/interval_ms 范围随 spike 实测落定并写明出处），缺失/超范围回落缺省；缺省值由 1.1 spike 实测定（候选起点 quality≈60/max_width≈1280/interval≈1000ms，**最终值以实测 + 配置表为准，不写死魔数**）。
- [x] 5.3 `lib/core/headless_core.dart` 加 `browser.screenshot` RPC：`_registerMethods` 实现 + 进 `kCoreRpcMethodNames`；入参 `{sessionId, groupId?, memberId?, quality?, maxWidth?}`；**核心构造 handle**：groupId+memberId 齐全 ⇒ `GroupMember.memberHandle(groupId, memberId)`，否则 `handle = sessionId`（MUST NOT 把组 id 当成员 context 名）；缺失/无存活会话返回可归因 JSON-RPC 错误。
- [x] 5.4 清理 `lib/services/agent.dart::_postProcessToolResult` 读 `parsed['divergent']/note` 的死代码分支（worker 停发 divergent 后恒空串，属本 change 引入的死代码，随本 change 删）。
- [x] 5.5 `test/unit`：RPC 注册一致性（`kCoreRpcMethodNames` vs `_registerMethods`，漏注册抛 StateError）；截图配置键解析（有值/缺省/超范围回落）；**handle 构造**（groupId+memberId → `G::m1`，缺省 → sessionId）。【test/unit】
- [x] 5.6 `test/integration`：`browser.screenshot` 单聊按 sessionId 路由、**群成员两成员各自截图不串**、**按组 id（无 groupId/memberId）路由返回可归因错误而非空白页**、省略参数走配置缺省。【test/integration】

## 6. Web 浮窗 + 工具卡入口

- [x] 6.1 `web/src/chat/model.ts` 工具卡模型携带 `sessionId` + `groupId` + `memberId`（群成员事件 payload 已有 groupId/memberId）。
- [x] 6.2 `web/src/components/ToolCard.tsx` 给 `browser_*` 卡加「看页面」入口（仅浏览器工具；不破坏折叠态严格单行 24px）；非浏览器卡无入口。
- [x] 6.3 新增应用内浮动截图面板组件：点入口开面板（复用 panel/overlay 形态，无 OS 窗口），按 `browser.screenshot.interval_ms` 轮询 `browser.screenshot {sessionId, groupId?, memberId?}` 以 `<img>` 显示 base64 JPEG；关面板停轮询、浏览器后台继续；失败显示可归因错误态；不接管/不输入。
- [x] 6.4 web vitest：工具卡入口（browser 有/非 browser 无）、浮窗轮询/关窗停拉/错误态、**群成员卡带 groupId+memberId 发 RPC**。【web vitest】
- [x] 6.5 web e2e puppeteer：浏览器卡折叠 24px 不破、点入口开浮窗真实渲染、群成员卡路由参数正确。【web e2e】

## 7. 孤儿进程可靠清理

- [x] 7.1 加强进程树清理：`in_job=false`（宿主已在 job 内、AssignProcessToJobObject 失败）路径也能可靠回收 Edge 子/孙进程（`_descendant_processes` 全树扫描）；worker 退出/被杀时不残留。
- [x] 7.2 验证浏览器任务结束/worker 被杀后无残留 msedge 子进程（进程树扫描断言）。【test/integration】

## 8. Live 验证重做（无头核心，关白屏缺陷条）

- [x] 8.1 新 `integration_test` 无头核心 live 用例：经 `agent.send` RPC 驱动真模型真 sidecar 跑多步浏览（navigate→type→snapshot→click→snapshot），读 `sidecar.log` 的 `browser-record:` 通道验收（navigate 成功、keyword 使用、click 后 snapshot_len 变化、landing 页反幻觉 token、stay-hidden）；最终回复取 `agent.send` 响应的 `finalText`（替代 ChatScreenState.finalAssistantReply）；断言前 dump 实际记录。【integration_test --tags live】
- [x] 8.2 视觉验收：经 `browser.screenshot` 通道产**页面截图（JPEG）**存 `test/live_visual/`，主循环 `read_image` 读图——按本 change 新增 `live-test-visual-acceptance` delta 的「无头核心 live 页面截图证据」条款执行（**不声称满足窗口版 RepaintBoundary 条款**；截图失败留日志不阻断、失败路径也尝试留图、捕获失败删旧图）。【integration_test】
- [x] 8.3 产出关闭白屏缺陷条的三项证据（headless live 真跑通过 + 页面截图视觉验收 + 无孤儿进程残留），供主循环按**诚实口径**更新 `TODO.md` 缺陷条（白屏条在 TODO.md，known-bugs.md 无此条）：关闭措辞限定「headed 浏览器白屏问题类随 headless 溶解、live 重验通过」，**不声称 App 间歇冻结已修**（台账 #16：未复现≠已修复）。（子 agent 不编辑 TODO/RoadMap。）
- [x] 8.4 旧 Flutter 窗口版 `integration_test/browser_live_test.dart` 退役/替换注明（自句柄化后已坏，由 8.1 无头核心用例取代）。

## 9. 文档同步（同 change，能失败验收）

- [x] 9.1 `Docs/user-guide/tools-browser.md` 更新到 headless：默认全隐无 OS 窗口、模型代调、「看页面」入口开应用内浮窗（开/关行为、只看不操作）、失败症状、已知限制（headless 反爬差异、轮询预览非实时、**截图只截视口非全页（full_page=False）**、不做接管/screencast/OS 小窗）；MUST NOT 再声称默认 headed 可见窗口。
- [x] 9.2 `Docs/user-guide/configuration.md` 加 `browser.screenshot.*` 键表（**默认值 + 合法范围 + 出处** + 可照抄 JSON 示例；quality 1–100 JPEG 硬限）。
- [x] 9.3 `Docs/user-guide/web-core-shim.md` RPC 表加 `browser.screenshot` 独立一行（第一列，入参含 groupId/memberId 说明）。
- [x] 9.4 守卫归属（对抗验证纠正）：RPC 表第一列守卫是 **`test/unit/web_core_docs_test.dart`**（按表行解析对照 `kCoreRpcMethodNames`）；截图配置键双向一致守卫是 `test/unit/user_docs_test.dart`；两份都跑绿。【test/unit】
- [x] 9.5 归档同步预备：在归档报告任务里写明——归档时除应用 Requirements delta 外，须**显式重写主 spec `openspec/specs/browser-tool/spec.md` 的 `## Purpose`**（去 user-visible/headed 描述、把 in-app page display 移出 out-of-scope；openspec delta 无 Purpose 块载体，不同步会留下 Purpose↔Requirements 自相矛盾）。

## 10. 全量验证

- [x] 10.1 `scripts/sync_sidecar_dll.ps1` 刷新 DLL → `flutter analyze`（改动文件无新增问题）→ `flutter test` 全量（串行 `-j 1` 避 command_tool 并发 flake）。
- [x] 10.2 web vitest + e2e（layout/group）全量绿。
- [x] 10.3 `design_audit` 浮窗/工具卡（对比度/命中尺寸/网格）。
- [x] 10.4 C++ 全量：`cmake --build` + `ctest` 复跑（§4 后若有 C++ 改动）。【sidecar/test】