## MODIFIED Requirements

### Requirement: 无头核心进程独立启动并回显访问地址

系统 SHALL 提供Rust 宿主及独立业务进程组成的无头入口，通过原生接口加载 C++ sidecar。核心 SHALL 仅绑定回环地址。

监听端口 SHALL 按以下优先级决定：显式 `--port <n>` > 配置项 `core.port` > 环境的具名默认端口（日常出厂 16705、开发使用独立固定默认值，均登记在用户文档）。`--port 0` SHALL 保留「交回 OS 分配」的调试与测试形态。端口值 MUST NOT 以裸数字出现在代码里，SHALL 来自配置项默认值或具名常量。合法范围 SHALL 是 1–65535（TCP 端口域）。`<1024` 的低端口 MUST NOT 被描述成「需要管理员权限」——Windows 上没有 Unix 式特权端口（对抗审查实测非提权绑定 80 与 1023 均成功），它只是容易与系统服务相撞，文档 SHALL 写「不推荐」而不是「需要提权」。配置项 `core.port` 缺席、不是整数或越界时 SHALL 回落默认常量并留一行日志（回落可见，不静默），MUST NOT 因此拒绝启动；`--port` 是显式输入，非法时 SHALL 报错退出（不猜用户意图）。

启动输出 SHALL 回显实际可访问的 `http://127.0.0.1:<port>` 地址。端口被占用导致绑定失败时，核心 SHALL 抛可归因的启动失败（消息含端口号与「改 `core.port` 或用 `--port` 指定另一个端口」），MUST NOT 静默改用其它端口。**配置文件不存在时 SHALL 以空配置启动并 serve 首启向导**（web-management-ui 引入，修改原 notFound 拒启动门），使 web 端能独立完成首启；配置 malformed 仍 SHALL 可归因失败。

#### Scenario: 启动无头核心

- **WHEN** 以无头入口启动核心进程
- **THEN** 进程不依赖桌面引擎即可运行，加载 sidecar 成功，并在输出中回显一个实际可访问的回环 URL（端口与进程实际监听端口一致）

#### Scenario: 固定端口取自配置

- **WHEN** 配置文件里写 `core.port` = 9000，且启动时没有传 `--port`
- **THEN** 核心监听 9000，回显的 URL 端口是 9000（不再是 OS 随机分配的端口）

#### Scenario: 显式参数覆盖配置

- **WHEN** 配置里写 `core.port` = 9000，启动时传 `--port 9100`
- **THEN** 核心监听 9100，配置里的值不生效且配置文件不被改写

#### Scenario: 显式 0 交回 OS 分配

- **WHEN** 启动时传 `--port 0`
- **THEN** 核心回到旧形态：由 OS 分配端口并回显实际端口（测试与调试依赖这条形态）

#### Scenario: 配置项非法时回落默认并留日志

- **WHEN** 配置里 `core.port` 是字符串、0、负数或大于 65535
- **THEN** 核心仍启动并绑定默认端口的同值端口，输出一行说明「取值非法已回落默认」；MUST NOT 静默无声

#### Scenario: 端口被占用可归因

- **WHEN** 目标端口已被另一个进程占用
- **THEN** 核心以可归因的启动失败退出，消息里点名端口并给出「改 `core.port` 或 `--port`」的出路；MUST NOT 换一个端口偷偷启动

#### Scenario: 低端口不被说成需要提权

- **WHEN** 用户文档与错误提示提到 `<1024` 的端口
- **THEN** 措辞是「容易与系统服务相撞、不推荐」，MUST NOT 出现「需要管理员权限」这类与 Windows 事实不符的说法

#### Scenario: 空配置启动供向导

- **WHEN** 配置文件不存在时启动无头核心
- **THEN** 核心以空配置启动并 serve 首启向导（而非拒启动退出），web 可打开完成首启配置

#### Scenario: 坏配置仍可归因失败

- **WHEN** 配置文件存在但 malformed
- **THEN** 核心可归因失败（指明配置损坏），不静默以空配置覆盖

#### Scenario: 发布布局启动核心
- **WHEN** 壳指定当前环境并使用清单中的核心入口从发布目录启动
- **THEN** 核心找到同一版本的 sidecar 和静态页面，使用指定环境的数据根、锁和监听端口

### Requirement: 无头组合根完整复刻启动逻辑
无头组合根 SHALL 执行数据库初始化、工具目录播种与条件注册（基础工具+load_skill+按 search/browser 可用性动态注册）、发送门禁与 summaryStoreOpen 真实谓词。默认模板 SHALL 能成功创建实例并 send，MUST NOT 因 ToolCatalog 为空抛 UnknownToolsException 或因摘要存储谓词为假静默禁用摘要。桌面和无头运行 SHALL 共享工具播种实现，避免复制分叉。

#### Scenario: 默认模板可创建并发送
- **WHEN** 无头核心以默认 general 模板创建会话并发送消息
- **THEN** 工具目录已播种、实例创建成功、send 端到端走通，不抛 UnknownToolsException

#### Scenario: 摘要存储不被静默禁用
- **WHEN** 数据库已打开时创建实例
- **THEN** summaryStoreOpen 谓词为真，摘要存储可用，而非默认 _neverOpen 的静默禁用

### Requirement: 浏览器按需截图 RPC
核心 SHALL 暴露 JSON-RPC 方法 `browser.screenshot`，**按浏览器 context 句柄（handle）**路由到对应活跃页截图，供应用内按需浮窗轮询。它是**请求-响应**形状，MUST NOT 引入新的推送通道（浮窗靠客户端轮询本方法）。

- 入参 SHALL 是 `{sessionId, groupId?, memberId?, quality?, maxWidth?}`。**核心构造 handle**：`groupId` 与 `memberId` 齐全 ⇒ `handle = GroupMember.memberHandle(groupId, memberId)`（即 `'$groupId::$memberId'`，复用既有函数）；否则 `handle = sessionId`（单聊 handle==sessionId）。核心据 handle 经 `SidecarBridge.browserScreenshot(handle, ...)` 路由到 sidecar `browser_screenshot`，与 `browser_snapshot` 同 FFI 路径（设 current context、走同一 worker-lifecycle lock 与代次），但**不隐式 open 会话**。`quality`/`maxWidth` 省略时取配置缺省。
- **MUST NOT 把 sessionId 当作群成员的 context 名**：群成员的 sessionId 是组 id，组 context 正常流程从不跑浏览器操作；按 sessionId 路由会命中组 context 并截到空白页。浏览器 context 名是 handle（成员=`groupId::memberId`），不是 sessionId。
- 成功响应 SHALL 是 `{ok:true, image, mime, width, height, byteLength, url, title}`：`image` 是 base64 编码 JPEG，`mime` 为 `image/jpeg`，`byteLength` 是解码后字节数。截图 SHALL 只反映**该 handle 对应 context** 的活跃页，MUST NOT 串到别的 context。
- `sessionId` 缺失/空白、或对应 context 无存活浏览器会话（未知/死亡/代次陈旧/已注册但从未开浏览器会话）/浏览器栈不可用 SHALL 返回可归因的 JSON-RPC 错误（指明 sessionId/handle 与原因），MUST NOT 静默返回空图、假装截了图、或隐式开空白会话。
- 截图质量/降采样宽上限/浮窗轮询间隔 SHALL 由配置键 govern（`browser.screenshot.quality` / `browser.screenshot.max_width` / `browser.screenshot.interval_ms`），**含合法范围**（quality 1–100 JPEG 平台硬限；max_width/interval_ms 范围落配置表），缺省值与范围 SHALL 落在 `Docs/user-guide/configuration.md` 配置键表；超出范围回落缺省；MUST NOT 写死魔数。image type 固定 JPEG（枚举选择，非配置上下限）。
- 方法名 SHALL 出现在 Rust RPC 方法目录 里、与 实际方法注册 的实现一致（遗漏由兼容性检查报告），并 SHALL 在 `Docs/user-guide/web-core-shim.md` 的 RPC 表里占独立一行（守卫 `scripts/check_native_sources.py` 按 RPC 表第一列逐行核对，整篇子串出现不算过）。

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
- **WHEN** 核心启动并注册方法，对照 Rust RPC 方法目录 与 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `browser.screenshot` 可被调用；Rust RPC 方法目录 与 实际方法注册 一致（遗漏由兼容性检查报告）；`scripts/check_native_sources.py` 核到文档 RPC 表第一列有 `browser.screenshot` 独立一行

#### Scenario: 截图参数走配置缺省与范围
- **WHEN** 客户端调用 `browser.screenshot` 省略 `quality`/`maxWidth`，或给一个超出合法范围的值
- **THEN** 截图按配置键缺省执行（超范围回落缺省），缺省值与合法范围在 `Docs/user-guide/configuration.md` 配置键表里可查；不存在写死的魔数

### Requirement: 核心优雅停机

核心 SHALL 暴露 JSON-RPC 方法 `core.shutdown`（无参数）。**时序 SHALL 是「先回包、再停机」**：handler 只返回 `{"ok": true}`（并登记「响应已刷出」回调），WebSocket 侧先把响应写出、再关闭该连接，然后才触发停机。MUST NOT 先停机再回包——那样连接会被提前关掉，响应留在队列里，调用方看到的是「调了但没回」。

核心 SHALL 提供**入口与测试共用的**停机等待点 ：等待「`core.shutdown` 的响应已刷出」或 SIGINT，随后执行停机并返回停机报告。测试 MUST NOT 自拼一套停机序列（否则验的是测试自己）。

停机顺序 SHALL 是：对所有运行中的 Agent 调 `cancel()` → **等待在途整轮收尾**（等待任务结束；`cancel()` 只是同步置取消标志、不等待整轮结束，少了这一步「收尾事件在通道关闭前到达」在实现上不成立）→ 断开 WebSocket 客户端 → 关闭 HTTP 服务器 → 销毁 Agent → 关闭数据库 → 释放单实例锁，随后进程退出。**停机异常 SHALL 可见**：`stop()` 期间 `disposeAll` / 数据库关闭的失败 MUST NOT 被吞成一行日志——每一项 SHALL 进停机报告的告警清单并写入核心日志；有告警时进程退出码 SHALL 非 0（与既有的 1=启动失败、2=参数错误区分）。

该方法名 SHALL 出现在 Rust RPC 方法目录 里、与 实际方法注册 的实现一致（漏注册即抛错），并 SHALL 出现在用户文档里：`web-core-shim.md` 的 RPC 表补齐它单独一行（该守卫按 RPC 表首列逐行核对）；管理屏 `web-management.md` 的管理 RPC 表也补一行（**该守卫只是整篇子串检查** `text.contains`，不是按表行——本 change 如实写明这条强度差异，不把两者说成一样强）。

调用之后 MUST NOT 遗留服务器监听或锁占用：同一端口与同一锁文件上的下一次核心启动 SHALL 成功。`core.shutdown` 落在「本机回环、无鉴权」的服务面上——任何本机进程（包括本机网页）都能关掉核心——这两条边界 SHALL 写进用户文档的已知限制。

#### Scenario: 调用后先回包再停机且锁释放

- **WHEN** 客户端经 WebSocket 调用 `core.shutdown`
- **THEN** 客户端收到 `{"ok": true}` 响应（不是连接被直接掐断），随后核心停止服务、释放单实例锁并以 0 退出；用同一锁路径再启动一个核心 SHALL 成功

#### Scenario: 方法与清单、两处文档一致

- **WHEN** 核心启动并注册方法
- **THEN** `core.shutdown` 可被调用，Rust RPC 方法目录 与实现一致，`Docs/user-guide/web-core-shim.md` 的 RPC 表与 `Docs/user-guide/web-management.md` 的管理 RPC 表里都有它单独一行

#### Scenario: 停机有告警时退出码非 0

- **WHEN** 停机过程中销毁 Agent 或关闭数据库抛错
- **THEN** 停机报告带上告警、日志里逐条写明，进程以非 0 码退出（不是假装成功）；壳侧把它记成「停机有告警」而不是崩溃

#### Scenario: 停机不破坏数据

- **WHEN** 在有会话数据的情况下调用 `core.shutdown` 后重新启动核心
- **THEN** 会话与消息仍可读（正常关库路径，不是被强杀后的残留状态）

#### Scenario: 在途发送被取消而不是被强杀

- **WHEN** 调用 `core.shutdown` 时某会话正在流式回复
- **THEN** 该 Agent 先被取消（在途发送收到取消）、在途整轮被等待收尾，通道关闭前客户端收到收尾事件，随后才关服务器与数据库；MUST NOT 只置取消标志就关通道

## ADDED Requirements

### Requirement: 同一数据根单核心运行

无头入口与桌面入口 SHALL 对同一数据根使用相同独占锁并在指南中说明。开发壳可连接身份已验证的独立开发核心。

#### Scenario: 同根重复启动
- **WHEN** 已有实例持锁时再启动新核心
- **THEN** 新进程在读写 DB 或清理 spill 之前即明确拒绝。

## REMOVED Requirements

### Requirement: 核心业务层与 Flutter foundation 解耦且行为不变
**Reason**: 旧引擎已移除。
**Migration**: Rust 核心兼容性以独立协议与历史数据为准。

### Requirement: 与 Flutter 界面并行共存
**Reason**: 旧 UI 不再维护。
**Migration**: 按同根互斥约定运行，回退仅使用外部历史完整包。
