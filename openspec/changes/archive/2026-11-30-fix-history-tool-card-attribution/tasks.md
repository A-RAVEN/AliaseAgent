## 1. 前端轮次对齐加载（design D1）

- [x] 1.1 在 `web/src/chat/paging.ts` 抽一个纯函数（如 `extendToTurnStart`）：给定已加载页与「取更早页」请求函数，若页首是 assistant（轮次中段）则续取更早页直到纳入该轮 user 消息或无更早；返回补全后的消息与游标。处理「会话以 assistant 开头」边界（取到无更早即停，不无限循环）。
- [x] 1.2 在 `web/src/App.tsx` 的 `loadLatestPage` 与 `loadEarlier` 接入 1.1：首屏与上翻都按轮次补全；保持 `currentSessionIdRef` 竞态守卫、游标幂等、`prependOlder` 按 id 去重；`HISTORY_PAGE_SIZE` 仍为下限不新增常量。`renderMessages` 去重算法不改（design D2）。
- [x] 1.3 【返工·2026-11-30 用户拍板并入】群聊事件重载成功路径改合并（design D5）：在 `web/src/chat/paging.ts` 抽纯函数（如 `mergeGroupLatest`，与单聊 `restoreMessages` 同形语义：保留已加载更早消息、按 id 更新/追加最新页、游标只在更旧时前移）；`web/src/App.tsx` 的 `loadGroup` 成功路径用它替换无条件 `setGroupMessages(page.messages)`（消息事件与 `group.chain.completed` 触发的重载都走这里）；切群首屏仍是替换语义（`activateSession` 路径不动）；失败路径行为不变。红先：先写 2.3 用例看红再实现。

## 2. 前端纯函数测试（vitest）

- [x] 2.1 `web/src/chat/paging.test.ts` 增「轮次对齐」用例：页首落轮中→补到 user 边界；长轮次（>pageSize）整体取回；单消息轮；会话以 assistant 开头。判据：去掉轮次对齐逻辑这些用例必须红。
- [x] 2.2 `web/src/chat/render.test.ts` 增「完整轮次工具卡归属稳定 + 单消息轮工具不丢」用例：完整轮次下工具卡在源中间消息、最终消息只渲染正文；上翻prepend 更早轮次后已加载轮次归属不变；单消息轮工具卡照常渲染。判据：把单消息轮工具跳过、或令归属随 prepend 漂移，用例必须红。
- [x] 2.3 【返工】`web/src/chat/paging.test.ts` 增「群聊事件重载合并」用例：已加载更早页 + 事件重拉最新页 → 旧消息保留在原位置、新消息按 id 追加/更新、`groupEarlierCursor` 不后退；重复重载幂等（不重复追加）；切群首屏仍是替换。判据：把合并改回整体替换（`setGroupMessages(page.messages)` 语义）这些用例必须红。

## 3. 后端数据契约回归（Dart，钉住轮次对齐所依赖的分页数据）

- [x] 3.1 `test/integration/web_core_rpc_test.dart` 增「长轮次跨页消息完整」用例：构造一个长于 pageSize 的轮次（多条中间 assistant + 一条聚合最终消息），`message.query` 尾锚 + 反向游标逐页取回，断言全部消息取回、不丢不重、seq 连续。判据：分页 SQL 若丢/重消息该用例红（后端虽不改，此用例钉住前端所依赖的契约）。

## 4. 真实渲染验收（puppeteer）

- [x] 4.1 `e2e/` 增长会话上翻用例：真实核心 + 长会话（含 >pageSize 的轮次），上翻加载更早页，断言聚合轮工具卡不跳动、最终消息只渲染正文、滚动位置不跳；留截图供 `read_image` 视觉验收。判据：还原轮次对齐前该用例红（工具卡 6→0 跳动可断言）。
- [x] 4.2 【返工】`e2e/` 增「群聊事件重载窗口稳定」用例：真实核心 + 群聊，先上翻加载更早页（「加载更早」入口位置上移），再触发一条新消息（user/assistant 事件重载成功），断言已加载的更早消息仍在原处、「加载更早」入口不后退、滚动位置不跳；留截图供 `read_image`。判据：把 `loadGroup` 成功路径改回整体替换该用例必须红（复现用户 2026-11-30 实测的「聊着聊着上面的内容都没了」）。

## 5. 文档同步与验证清单

- [x] 5.1 更新 `Docs/user-guide/` 聊天屏历史加载说明（轮次整体加载、工具卡归属稳定、单消息轮工具不丢、**群聊消息事件重载保留已加载窗口**）；`README.md` 功能索引如需同步。
- [x] 5.2 文档守卫：user-guide 写的界面行为/文案与代码 grep 一致（能失败的验收）。
- [x] 5.3 验证清单逐层跑并贴实际输出：`flutter analyze`（改动文件无新增问题）→ `scripts/sync_sidecar_dll.ps1` 后全量 `flutter test`（含 3.1 与 `test/unit/openspec_proposal_test.dart` 守卫）→ web vitest（2.1/2.2）→ puppeteer（4.1）+ 截图视觉验收；`openspec validate` 通过。