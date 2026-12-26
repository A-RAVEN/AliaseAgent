# 聊天工作区自动化验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

## 浏览器与前端

在 Windows 的 PowerShell 中从仓库执行。浏览器脚本默认使用本机 Edge，也可通过 `EDGE_PATH` 指定可执行文件。

```powershell
Push-Location web
npm test
npm run build:harness
node e2e/layout.mjs
npm run build
node e2e/chat_ops.mjs
npm run e2e:group-activity
node e2e/group_owner.mjs
$env:GROUP_TEST_FILTER='群工作区布局'
node e2e/group.mjs
Remove-Item Env:GROUP_TEST_FILTER
Pop-Location
```

| 检查 | 结果与覆盖 |
| --- | --- |
| 前端单测 | 38 个文件、383 个用例通过。最新一轮加入真实双击发送后，第二击不能触发停止的回归用例。覆盖编辑器展开及输入法、能力待确认与重新查询、同一发送标识的回执与原载荷重试、断线重开、主动发两次相同文字、跨会话独立发送。群视图覆盖八行草稿、回复对象、阅读锚点、暂停卡原尝试与另一端先处理。目录覆盖缺省值、盘符根、UNC 根和同前缀长路径的末段。[Composer](../../../../../web/src/components/Composer.test.tsx) · [SendTracker](../../../../../web/src/chat/sendTracker.test.ts) · [群视图](../../../../../web/src/group/GroupView.test.tsx) · [目录](../../../../../web/src/workspace/model.test.ts) |
| 布局 | 32/32 通过。在 360px 宽、300px 高的模拟键盘视口中，从提示词详情返回后八行草稿可滚动，上一条回复可见高度 42px，模板触控区 74 × 44 CSS px，发送按钮底端 292px，页面无横向溢出。另覆盖桌面展开收起、历史锚点、上下文详情和附件预览。[layout.mjs](../../../../../web/e2e/layout.mjs) |
| 聊天操作 | 8/8 通过。覆盖切模板保留原图、明确按文字降级、忙碌后沿用原标识与附件引用重试、继续编辑独立草稿、通用 RPC 错误后仅查询回执，以及换到读图模板后原历史仍显示降级。手机返回列表再进入同一会话，或在会话内收到配置事件时，模板目录与实际图片能力同步刷新，原稿和原图保留。包含 Chromium 输入法事件与群成员私有过程隔离。[chat_ops.mjs](../../../../../web/e2e/chat_ops.mjs) |
| 群活动与群主 | 两个脚本通过。真实核心连接隔离夹具，验证跨成员重复工具标识的归属、分页锚点、重连及重启后的历史、私有详情隔离、迟到及失败结果。群主用例覆盖设置、清除、排序、忙碌编辑、移除和群主 HTTP 500 时停止分发。[group_activity.mjs](../../../../../web/e2e/group_activity.mjs) · [group_owner.mjs](../../../../../web/e2e/group_owner.mjs) |
| 群工作区布局 | 定向用例通过。1280px 桌面及 390px 手机宽度下量得回复对象控件高度 28px 和 44px，切换保留草稿及回复对象，PC 目录可查看。模拟剩余视口高 325px 时，发送底端 321px、上一条回复可见 62px，点击展开保留编辑焦点。[group.mjs](../../../../../web/e2e/group.mjs) |

若已有运行中的 `web/dist`，可用 `npm run build -- --outDir "$env:TEMP/alias-workspace-single-dist"` 将聊天操作测试构建到临时目录，再设 `$env:CHAT_OPS_DIST="$env:TEMP/alias-workspace-single-dist"` 后运行 `node e2e/chat_ops.mjs`。

## 核心与回执

从仓库根目录执行。

```powershell
历史窗口测试 --no-pub test/integration/web_management_rpc_test --plain-name '图片预检按当前实例生效，历史按原提交记录文字替代'
历史窗口测试 --no-pub test/integration/web_management_rpc_test --plain-name '另一客户端在配置事件后可以读到新模板'
历史窗口测试 --no-pub test/integration/mobile_remote_access_test --plain-name 'desktop enables an isolated gateway, two phones pair and only the revoked socket closes'
```

- 图片预检集成用例通过。区分运行中实例与修改后模板的新实例，检查过期预检在受理前拒绝、仅文本模式请求含替代文字、读图模式请求含图片块。同一标识重复提交只落一条用户消息，历史读取保留原附件和当时的图片输入模式。[图片预检集成](../../../../../test/integration/web_management_rpc_test)
- 跨客户端目录同步用例通过。保存模板后，另一个已连接客户端收到空载荷配置事件并读到新增模板；已配对网关收到同样的事件。[核心目录集成](../../../../../test/integration/web_management_rpc_test) · [已配对网关集成](../../../../../test/integration/mobile_remote_access_test)
- 已配对网关的定向集成用例通过。原发送延迟、查询先返回 `unknown`，放行后原连接丢失回执，重连按原标识读回一条公开消息和一个成员步骤，并在接收侧核对只执行一次工具。新草稿保留与等待期间不重放由 Web 测试覆盖。[已配对网关集成](../../../../../test/integration/mobile_remote_access_test) · [SendTracker](../../../../../web/src/chat/sendTracker.test.ts)

浏览器中的模拟键盘视口和 Chromium 输入法探针用于验证页面几何及编辑行为。Windows 原生壳、配对后的 Android WebView、系统键盘候选栏与鼠标边缘命中以现场验收为准。[验收任务与判据](../tasks.md#4-windows-和-android-鼠标验收)
