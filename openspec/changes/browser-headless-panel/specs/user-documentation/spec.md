## ADDED Requirements

### Requirement: 浏览器 headless 与按需小窗的用户文档

`Docs/user-guide/tools-browser.md` SHALL 用中文写给没读过代码的人，并随本 change 更新到 headless 现状：浏览器工具默认**全隐 headless**（不再产生用户可见的 OS 窗口），模型代用户调用（用户不直接调工具）；可见性是**可选**的——点 `browser_*` 工具卡上的「看页面」入口开**应用内浮动面板**看当前页截图，关掉浮窗停拉、浏览器后台继续，浮窗只看不操作（不接管/不输入）。文档 SHALL 写清：入口在哪里（浏览器工具卡上）、怎么开/关浮窗、截图配置键、失败时看到什么（浮窗里的可归因错误态、浏览器栈不可用时的可读错误）、以及已知限制。

`Docs/user-guide/configuration.md` SHALL 写出截图配置键表（`browser.screenshot.quality` / `browser.screenshot.max_width` / `browser.screenshot.interval_ms`），含每项**默认值与合法范围**（quality 范围 1–100，JPEG 平台硬限；max_width/interval_ms 范围由 spike 实测定并写明出处），并给一段可照抄的 JSON 示例。这些键 SHALL 与产品代码配置解析路径双向一致：文档当成配置键写出的每个键都能在代码解析路径里找到，代码解析的每个键也在文档里出现（守卫 `test/unit/user_docs_test.dart` 核对）。

文档 MUST NOT 再声称浏览器默认是用户可见的 headed 外置窗口（那已不是现状）；MUST NOT 声称浮窗能接管或向页面输入；SHALL 如实写出 headless 的已知限制（如某些站点 headless 下反爬行为可能不同、浮窗是轮询预览非实时帧、**截图只截视口（`full_page=False`，折叠线以下不截、非全页）**、不做 screencast/常驻指示器/OS 小窗）。`README.md` 的功能文档索引 SHALL 仍链接 `tools-browser.md`（索引与目录双向一致，既有守卫核对）。

#### Scenario: 文档更新到 headless 且被索引
- **WHEN** 读 `Docs/user-guide/tools-browser.md` 与 `README.md` 索引
- **THEN** 文档把浏览器描述成默认全隐 headless、可见性靠工具卡「看页面」入口开应用内浮窗，MUST NOT 声称默认 headed 可见窗口；`tools-browser.md` 仍被索引链接，双向一致断言全绿

#### Scenario: 截图配置键双向一致
- **WHEN** 跑 `test/unit/user_docs_test.dart`
- **THEN** `browser.screenshot.*` 每个键都出现在 `configuration.md` 的键表/示例里，且文档里这些键都能在产品代码配置解析路径里找到；代码解析了而文档没写的键 SHALL 让该用例失败

#### Scenario: 浮窗操作与限制写清
- **WHEN** 通读 `tools-browser.md` 的浮窗与限制段落
- **THEN** 写明入口在浏览器工具卡、开/关浮窗的行为（关浮窗停拉但浏览器继续）、只看不操作，以及已知限制（headless 反爬差异、轮询预览非实时、**只截视口非全页**、不做接管/screencast/OS 小窗）