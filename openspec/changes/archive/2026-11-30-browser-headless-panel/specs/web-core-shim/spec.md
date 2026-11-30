## ADDED Requirements

### Requirement: 浏览器按需截图 RPC
核心 SHALL 暴露 JSON-RPC 方法 `browser.screenshot`，**按浏览器 context 句柄（handle）**路由到对应活跃页截图，供应用内按需浮窗轮询。它是**请求-响应**形状，MUST NOT 引入新的推送通道（浮窗靠客户端轮询本方法）。

- 入参 SHALL 是 `{sessionId, groupId?, memberId?, quality?, maxWidth?}`。**核心构造 handle**：`groupId` 与 `memberId` 齐全 ⇒ `handle = GroupMember.memberHandle(groupId, memberId)`（即 `'$groupId::$memberId'`，复用既有函数）；否则 `handle = sessionId`（单聊 handle==sessionId）。核心据 handle 经 `SidecarBridge.browserScreenshot(handle, ...)` 路由到 sidecar `browser_screenshot`，与 `browser_snapshot` 同 FFI 路径（设 current context、走同一 worker-lifecycle lock 与代次），但**不隐式 open 会话**。`quality`/`maxWidth` 省略时取配置缺省。
- **MUST NOT 把 sessionId 当作群成员的 context 名**：群成员的 sessionId 是组 id，组 context 正常流程从不跑浏览器操作；按 sessionId 路由会命中组 context 并截到空白页。浏览器 context 名是 handle（成员=`groupId::memberId`），不是 sessionId。
- 成功响应 SHALL 是 `{ok:true, image, mime, width, height, byteLength, url, title}`：`image` 是 base64 编码 JPEG，`mime` 为 `image/jpeg`，`byteLength` 是解码后字节数。截图 SHALL 只反映**该 handle 对应 context** 的活跃页，MUST NOT 串到别的 context。
- `sessionId` 缺失/空白、或对应 context 无存活浏览器会话（未知/死亡/代次陈旧/已注册但从未开浏览器会话）/浏览器栈不可用 SHALL 返回可归因的 JSON-RPC 错误（指明 sessionId/handle 与原因），MUST NOT 静默返回空图、假装截了图、或隐式开空白会话。
- 截图质量/降采样宽上限/浮窗轮询间隔 SHALL 由配置键 govern（`browser.screenshot.quality` / `browser.screenshot.max_width` / `browser.screenshot.interval_ms`），**含合法范围**（quality 1–100 JPEG 平台硬限；max_width/interval_ms 范围落配置表），缺省值与范围 SHALL 落在 `Docs/user-guide/configuration.md` 配置键表；超出范围回落缺省；MUST NOT 写死魔数。image type 固定 JPEG（枚举选择，非配置上下限）。
- 方法名 SHALL 出现在 `kCoreRpcMethodNames` 里、与 `_registerMethods` 的实现一致（漏注册抛 `StateError`），并 SHALL 在 `Docs/user-guide/web-core-shim.md` 的 RPC 表里占独立一行（守卫 `test/unit/web_core_docs_test.dart` 按 RPC 表第一列逐行核对，整篇子串出现不算过）。

#### Scenario: 单聊按会话截到对应页
- **WHEN** 单聊会话甲的浏览器在页 A、会话乙的浏览器在页 B，客户端对甲调用 `browser.screenshot {sessionId: 甲}`
- **THEN** 核心取 handle=甲，返回 `{ok:true, image, mime, ...}`，图像是页 A（甲的活跃页）而非页 B，`url`/`title` 反映页 A

#### Scenario: 群成员按成员句柄路由
- **WHEN** 群 G 成员 m1（handle `G::m1`）浏览器在页 A、成员 m2（handle `G::m2`）在页 B，客户端调用 `browser.screenshot {sessionId: G, groupId: G, memberId: m1}`
- **THEN** 核心构造 handle=`G::m1`，返回 m1 的页 A 图像——不是 m2 的页，也不是组 context G 的空白页

#### Scenario: 无存活浏览器会话可归因失败（不隐式 open）
- **WHEN** 客户端对一个无存活浏览器会话的 handle（缺失 sessionId、未知/死亡 context、或已注册但从未开浏览器会话的组 context G 本身）调用 `browser.screenshot`
- **THEN** 返回可归因的 JSON-RPC 错误（含 sessionId/handle 与原因），不返回空图、不隐式开空白会话

#### Scenario: 方法注册与文档表一致
- **WHEN** 核心启动并注册方法，对照 `kCoreRpcMethodNames` 与 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `browser.screenshot` 可被调用；`kCoreRpcMethodNames` 与 `_registerMethods` 一致（漏注册抛 `StateError`）；`test/unit/web_core_docs_test.dart` 核到文档 RPC 表第一列有 `browser.screenshot` 独立一行

#### Scenario: 截图参数走配置缺省与范围
- **WHEN** 客户端调用 `browser.screenshot` 省略 `quality`/`maxWidth`，或给一个超出合法范围的值
- **THEN** 截图按配置键缺省执行（超范围回落缺省），缺省值与合法范围在 `Docs/user-guide/configuration.md` 配置键表里可查；不存在写死的魔数