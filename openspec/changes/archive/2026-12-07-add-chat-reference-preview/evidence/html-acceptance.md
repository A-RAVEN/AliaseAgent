# HTML 预览验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。


| 环境 | 两个受控来源的顶层对照 HTTP 请求 | 预览 HTTP、WebSocket、额外 TCP 连接、UDP 数据报 | WebView2 宿主消息对照 | 预览宿主消息、弹窗、下载 |
| --- | --- | --- | --- | --- |
| Edge 158.0.4370.33 | 各 1 次 | 均为 0 | — | — |
| WinForms WebView2 158.0.4370.61 | 各 1 次 | 均为 0 | 1 次 | 均为 0 |

两端均通过报告布局检查、月份切换、SVG 矩形宽度由 30 变为 60、Canvas 左上像素验证、在报告焦点内按 Escape 关闭、重开回到一月及截断内容按源码展示。程序在 Worker 内检查到 RTCPeerConnection、parent、open、chrome 均为 undefined。两个来源分别使用 127.0.0.1 和 localhost，使用同一个本机受控监听服务。测试没有访问真实外网。请求覆盖 fetch、WebSocket、WebTransport、相邻资源、外部 CSS 图像、iframe、object、文档刷新、脚本自身跳转、表单及链接，也核对了 WebView2 原生事件。参考文件读取与聊天可见性另外由核心测试覆盖。

报告脚本运行于不透明来源的专用 Worker。继承的 CSP 拒绝连接与外部脚本，Worker 本身没有 Window、WebRTC 或桌面桥。渲染端先在 inert template 中解析 HTML，然后使用 DOMPurify 和资源属性过滤，再挂载到禁止运行脚本的 iframe。渲染 iframe 的 CSP 单独限制资源，阻止 CSS 对外连接以及表单提交。脚本与可操作 DOM 通过消息桥分离。当前桥支持常见 DOM 更新、选择控件、内联 SVG 和 Canvas 2D，依赖浏览器原生布局度量、完整事件模型或其他未桥接浏览器接口的脚本可能无法运行。运行错误会在面板提示。

## 复测

在仓库根目录运行 `node web/e2e/reference_html.mjs`。脚本会启动本机 Vite fixture 和探针。可用 `EDGE_PATH` 指定 Edge。

WebView2 原生事件复测使用调试端口 43418。将 evidence 下的 webview2-probe 目录复制到临时目录后，分别在两个 PowerShell 运行。

```powershell
dotnet run --project "$env:TEMP/webview2-probe/probe.csproj" -- about:blank "$env:TEMP/alias-html-probe-observations.txt"
```

```powershell
$env:REFERENCE_WEBVIEW_DEBUG = 'http://127.0.0.1:43418'
$env:REFERENCE_WEBVIEW_LOG = "$env:TEMP/alias-html-probe-observations.txt"
node web/e2e/reference_html.mjs
```
