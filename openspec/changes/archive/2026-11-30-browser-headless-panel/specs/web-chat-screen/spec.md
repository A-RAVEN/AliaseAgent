## ADDED Requirements

### Requirement: 浏览器工具卡的按需页面浮窗
web 聊天屏 SHALL 给 `browser_*` 工具卡（`browser_navigate`/`browser_click`/`browser_type`/`browser_snapshot`）提供一个「看页面」入口，点击后在**应用内浮动面板**里显示该工具所属会话浏览器当前页的截图。可见性是**可选**的：默认不显示任何浏览器画面，用户主动点入口才看。

- 入口 SHALL 只出现在 `browser_*` 工具卡上；非浏览器工具卡 MUST NOT 出现该入口。入口 SHALL NOT 破坏工具卡折叠态严格单行 24px 的既有契约（折叠态高度仍由 `e2e/layout.mjs` 量得 24px）。
- 工具卡模型 SHALL 携带其所属会话 id 与成员身份：单聊带 `sessionId`；群成员卡带 `sessionId`（=组 id）+ `groupId` + `memberId`（成员事件 payload 已有 groupId/memberId）。入口据此对 `browser.screenshot {sessionId, groupId?, memberId?}` 发请求，由核心构造成员句柄路由（MUST NOT 把组 id 当成员 context 名）。
- 浮窗 SHALL 是应用内组件（复用现有 panel/overlay 形态），MUST NOT 创建 OS 级窗口。浮窗打开后 SHALL 按配置间隔（`browser.screenshot.interval_ms`）轮询 `browser.screenshot` 并以 `<img>` 显示返回的 base64 图像。
- 关闭浮窗 SHALL 停止轮询；浏览器进程 SHALL 继续在后台运行（关浮窗 ≠ 关浏览器）。浮窗 MUST NOT 提供接管/输入转发（只看不操作）。
- 截图请求失败 SHALL 在浮窗里显示可归因的错误态（含原因），MUST NOT 静默空白或假装有画面。

#### Scenario: 浏览器工具卡有入口、非浏览器卡没有
- **WHEN** 渲染一条含 `browser_navigate` 工具卡的消息和一条含 `read_file` 工具卡的消息
- **THEN** `browser_navigate` 卡有「看页面」入口，`read_file` 卡没有；浏览器卡折叠态高度仍是 24px

#### Scenario: 点入口开应用内浮窗并轮询截图
- **WHEN** 用户点某 `browser_*` 卡的「看页面」入口
- **THEN** 应用内浮动面板打开（无 OS 窗口），按配置间隔轮询 `browser.screenshot {sessionId: 该卡所属会话, groupId?, memberId?}` 并显示返回图像

#### Scenario: 关浮窗停拉但浏览器继续
- **WHEN** 用户关闭浮窗
- **THEN** 轮询停止，浏览器进程不被终止（后续浏览器工具调用仍在同一会话上继续）

#### Scenario: 群成员卡按成员句柄路由
- **WHEN** 用户在群聊里点某成员 `browser_*` 卡的「看页面」入口
- **THEN** 浮窗轮询带该成员的 `groupId`+`memberId`，核心构造成员句柄 `groupId::memberId`，显示的是该成员浏览器的页，而非别的成员、也不是组 context 的空白页

#### Scenario: 截图失败显示错误态
- **WHEN** 浮窗轮询时 `browser.screenshot` 返回错误（如会话已死）
- **THEN** 浮窗显示可归因的错误态（含原因），不静默空白