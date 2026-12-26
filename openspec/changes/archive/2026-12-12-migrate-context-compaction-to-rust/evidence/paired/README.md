# Windows 与配对 Android 同根读回

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-12 香港时间 18:33–18:38。三个阶段共用一次补验，使用已包含单聊、群调度与压缩的 Windows 1.5.0-rc.1。各阶段原候选各自的协议、回退与首次故障记录仍保留。此次没有重跑旧矩阵。

| 证据 | 覆盖 |
| --- | --- |
| [Android 前台截图](android-group-list.png) | 模拟器内已配对的原版 1.0.0 APK，PID 1850。前两行依次为“分工与待办 cf20b00d”和“图文核对 f5f3f794”。列表也保留后续原生版先前写入的“重连核对 4349cbb8”和“分工与待办 37096f58”。 |
| [Windows 单聊](desktop-single.png) | 同一会话中显示图片、首次模型文字、一次折叠工具调用、最终交付。CLI 用原发送 ID 查得 completed。 |
| [Windows 群聊](desktop-group.png) | 同一群的公开消息、群主阿岚、成员小林。CLI 核对最后一次用户消息序号 677 及完整回执。 |
| [模型请求观测](model-observations.jsonl) | 四次请求依次是首轮、生成摘要、仍保留近期原文、超过近期阈值后改用摘要。最后一笔 projection 为 true，raw 和 named 均为 false。 |

## 方法和限制

1. 先在隔离环境运行 `node web/e2e/android_paired_acceptance.mjs <候选目录> stage4-mix-network build/stage4-mobile-sqlite.dill --stage4 --network-ready --with-single`。使用包内 Rust 宿主、旧虚拟机、Web 和管理 CLI，测试专用 worker 通过本机 TLS 夹具接入原有 QA 配对。未使用公网隧道、重新配对或真实账号。网关模型响应由环回服务提供，实际调用了工具。
2. 早先失败时 WebView 发起请求时默认网络尚未建立。改为先核实默认网络和 DNS，保留证书及原设备。前台窗口已绘制，记录到 APK 请求的 WebSocket 101。只启动客户端并只读取图，没有触控或页面脚本。模拟器 PID 16340、65568 及监听退出。外层盘点还短暂观察到同路径的 emulator.exe，确认其退出后才开桌面。
3. 复用隔离目录 `%TEMP%/aliasagent-advanced-preview-n6Bk4l/data`。通过 `scripts/capture_group_cli_readback.ps1 -PairedReport stage4-mix-network` 在合成主目录启动同包桌面，只向程序提供系统路径。由包内 CLI 读回回执并通过 workspace.show 依次定位群和单聊。截屏来自同一可见窗口，壳 PID 62120、宿主 57496、业务 30452、端口 51470，已清理。
4. 本轮手机验收覆盖配对重连和会话列表同步。现有管理 CLI 仅能导航本机桌面，Android 端正文、工具卡、图片内容以及公网和实体手机表现均未据此判定通过。成员私有内容、交错调度与投影结论取自各自的协议测试。

## 标识

- 清单 SHA-256 为 `4292ea5a810b2624a503672901f7e6592aa3431621de4dc1a237b44ceecac851`，测试 worker 为 `1179e4bb46a68fa7695377d1ec649692143b44d21f47b6692472f32048540060`。
- 单聊 `f5f3f794-dfce-4b5f-b952-a42db348e851`，发送 `d0fea057-1838-48cd-8022-22b4c0d10b7d`。上传与读回图片的 SHA-256 为 `f4cef5033a9a9e85c5bbbaee531377393ccd19dff1d5710c49358d02d4f74488`。两次模型请求，一次 read_file。
- 群 `44ebb335-07fb-4b60-9ac2-ab8fe378fb35`，指定群主 `274bfba4-46d7-4318-944b-8b3bfb70fc90`。通过 CLI 建群、加入两位成员并指定群主。三次点名群主发言，发送 ID 分别为 `82ed6a4c-f1c4-41de-bc31-4cd862506790`、`7eb64cfb-fe4a-4426-9c39-2aa0a3e63275`、`04d32901-0522-427a-bf53-295e3e5a1275`。用户序号为 673、675、677。
- 原始运行记录保存在本机 `build/1d-transport-discovery/stage4-mix-network` 和 `build/stage4-desktop-pair.log`。
