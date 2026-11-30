## Why

长会话上翻加载旧聊天记录时，有几轮「像是重置了」——只显示 1、2 条消息，工具活动像被隐藏（用户 2026-11-29 实测）。已用真实库数据复现并定位：工具卡总数守恒、不是数据丢失，而是 `render.ts` 的全局工具 id 去重，叠加「最终消息整轮聚合 toolCalls」与「一轮可超过页大小」，使工具卡归属随加载页漂移、聚合轮显得被重置。spec `web-chat-screen` 早已要求「最终消息只渲染正文、不重复渲染聚合工具卡」，但现有全局去重实现在分页下不满足该意图，属实现缺陷。

## What Changes

- 工具卡归属稳定化：每张工具卡渲染在它的**源中间消息**处，不随分页加载顺序漂移；最终聚合消息只渲染正文（其 toolCalls 是整轮冗余副本）。
- 处理「单消息轮」边界：一轮若只有最终消息、没有中间消息（单步工具轮），其工具卡仍须渲染，不被「只从源中间消息渲染」误跳过。
- **群聊事件重载保留已加载窗口（2026-11-30 用户拍板并入，实测缺陷）**：群聊每条消息事件触发的 `loadGroup` 重载，成功路径无条件 `setGroupMessages(最新一页)`，把用户已上翻加载的历史收回「加载更早的消息」后面（用户原话「聊着聊着上面的内容都没了」）。改为合并语义（保留旧页 + 按 id 更新/追加，游标只前移不后退），与单聊 `restoreMessages` 对齐。
- 保持 live 与 history 渲染一致、空正文工具轮不产生空气泡、每工具一张折叠卡等既有契约不变。
- 补能失败的回归测试：纯函数渲染层（vitest）覆盖「跨页加载工具卡归属稳定」「单消息轮工具不丢」；真实渲染（puppeteer）覆盖长会话上翻。
- 同步用户文档（聊天屏历史加载的已知行为说明）。
- 不改后端：分页读（`message_page.dart`）、整轮聚合写库（`agent.dart` 的 `allTurnToolCalls`）、模型 replay（`api_message_builder`）均已核正确，不动。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `web-chat-screen`: 「消息与工具轮渲染一致且不产生空气泡」要求增补**分页下工具卡归属稳定**的条款与场景——工具卡归属源中间消息、不随上翻加载漂移；最终聚合消息只渲染正文；单消息轮的工具卡不丢。另 ADDED「群聊事件重载保留已加载消息窗口」——消息事件触发的组重载成功路径改合并语义（保留已加载旧页、按 id 更新/追加、游标只前移），切群首屏仍是替换。

## Impact

- 代码：`web/src/chat/render.ts`（`renderMessages` 去重/归属逻辑）、`web/src/chat/paging.ts`（轮次对齐 + 组合并纯函数）、`web/src/App.tsx`（`loadLatestPage`/`loadEarlier` 轮次对齐接入 + `loadGroup` 成功路径合并）；不动 Dart 核心与 C++ sidecar。
- 测试：`web/src/chat/{paging,render}.test.ts`（轮次对齐/归属/单消息轮/组合并）、`test/integration/web_core_rpc_test.dart`（长轮次跨页数据契约）、`e2e/`（长会话上翻 + 群聊事件重载窗口稳定，真实渲染）。
- 文档：`Docs/user-guide/` 聊天屏相关说明、`Docs/known-bugs.md`（已记本条）。
- 无 API / 数据库 / 协议变更；无 breaking。