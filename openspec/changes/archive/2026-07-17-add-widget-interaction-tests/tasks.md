## 1. 基础设施

> **禁止额外采集对话数据。** 只查原群相关成员的真实上下文和已有记录。禁止另设监听、另存、导出或复制。截图只验界面。下文为历史记录，旧取证方式不得复用。

- [x] 1.1 创建 `test/widget/` 目录结构，删除 `test/widget_test`（counter 模板测试）
- [x] 1.2 创建 `test/widget/helpers/test_utils`：共享 test data factory（创建测试用的 Session、Message、ToolCallActivity 实例）
- [x] 1.3 创建 `test/widget/helpers/fakes`：手写 `FakeSessionRepository` / `FakeMessageRepository`（mockito 对 concrete class 兼容性问题，改为手写 fake）

## 2. Tier 1 — 叶子 Widget 纯 UI 测试

- [x] 2.1 `test/widget/session_sidebar_test`：空列表渲染、"New Chat" 按钮存在、多 session 渲染、当前 session 高亮
- [x] 2.2 `test/widget/chat_area_test`：空消息列表 + "Type a message..." 占位、user/assistant 消息渲染、streaming 状态、空消息防发送
- [x] 2.3 `test/widget/tool_call_card_test`：tool card 渲染 tool name + input、status states (executing/done/error)

## 3. Tier 2 — Fake repo 交互流程测试

- [x] 3.1 `lib/main`：`ChatScreen` 新增可选参数 `sessionRepo` / `msgRepo`，默认行为不变
- ~~3.2 原版命令（见迁移前记录） 生成 mock 类~~ → 改用 `test/widget/helpers/fakes`（手写 fake repo，无需 code generation）
- [x] 3.3 `test/widget/chat_screen_test`：fake repo 注入 → 渲染 ChatScreen → 测试 session 列表加载、DI 构造函数验证

### 4. Checkpoint: 验收

| # | 验收项 | 通过标准 |
|---|--------|----------|
| A | 测试可运行 | 原版命令（见迁移前记录） 全部通过 |
| B | Tier 1 覆盖 | sidebar/chat/tool card 三个叶子组件每种状态至少一个 test case |
| C | Tier 2 覆盖 | ChatScreen 交互测试 mock 注入成功，至少 3 个 scenario |
| D | 无副作用 | 生产代码改动仅限 ChatScreen 构造函数签名（默认行为不变） |
