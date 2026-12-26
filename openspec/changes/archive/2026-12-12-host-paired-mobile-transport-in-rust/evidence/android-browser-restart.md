# Android 浏览器预览 V10/V11 的同根恢复

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

## Android 实际操作

在 19455 隔离入口的 5558 验收应用实际执行 `browser_navigate`，从工具卡点「看页面」后看到[较早的计数](android-browser-viewport-live-a.png)和[较晚的计数](android-browser-viewport-live-b.png)，表明真实环回页面持续运行。

这次 GUI 使用的 19455 是较早启动的夹具进程。其 paired 模式尚未执行 `restart-browser` 命令。因此实际恢复使用 Windows 本机 RPC 对已核明为 `test` 的 Rust 核心执行 `core.shutdown`，然后启动相同数据根中的同一 Rust/过渡版业务进程 组合。原 19455 TLS 监听及环回转发保持运行，重启后本机入口重新分配，移动 TLS 来源恢复。手机返回同一会话，点击原历史工具卡后看到[旧浏览器上下文不可用](android-browser-history-unknown-context.png)，[关闭预览后回到原聊天](android-browser-history-error-closed.png)。该次 GUI 结果不作为脚本命令运行的证据。

当次在线 worker 为 `mobile-edge-review-fixture.dill`，下方两个临时复验使用 `mobile-two-origin-fixture.dill`。此记录属于浏览器预览应用层恢复，不用于代替发布候选关停压力复验。

## 当前源码的脚本复验

使用两份全新测试根、独立 TLS 端口及本轮试验 CA，分别运行默认域的 `--mobile-supplement` 方式、备用精确域的 `--second-paired-origin` 方式。两份均在真实浏览器工具打开环回页后，执行文档中的 `restart-browser`。两份均验到新的进程启动标识、相同数据根、原浏览器工具卡仍可查、浏览器旧上下文不可用、原域严格 TLS 健康恢复，以及重启前配对的设备凭据续期返回 HTTP 204。

这两次协议复验未操作现有 5558 或 19455。两份新建测试进程在退出后清理，未输出邀请或设备凭据。[夹具复跑说明](../preview-fixture.md)
