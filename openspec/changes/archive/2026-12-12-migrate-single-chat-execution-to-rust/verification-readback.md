# 阶段 2 读回与截图复跑

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

## Windows 发布制品顺序回退

```powershell
node web/e2e/stage2_release_rollback_readback.mjs "$PreviousRelease" "$Stage2Release" stage2-aba-01 --preflight
node web/e2e/stage2_release_rollback_readback.mjs "$PreviousRelease" "$Stage2Release" stage2-aba-01
```

第一行只核对实际旧版和候选清单中的程序哈希。第二行在全新合成 `dev` 家目录顺序运行。旧版两段直接启动同包 旧虚拟机 和 kernel，候选阶段只开一次正式 Windows 壳。旧版先经 CLI 写入模板、合成会话并上传一张图片。候选 CLI 对同一会话读取原图片，执行经本机合成模型 SSE 驱动的真实 `read_file` 单聊，核对 Rust PID 实际拥有模型连接、HostExecution v1 固定诊断和公开用量。用 `workspace.show` 显示该会话，按本次壳 PID 和 EXE 只读截图。回退后用旧版 CLI 读取同一历史、工具、发送回执和图片，再改名并确认可写。每段先核对所属进程、端口与文件锁释放。

定向证据留在 `build/stage2-proof/<报告名>`。截图需离线确认显示实际会话和工具结果；失败时保留已完成的阶段、发送 ID 和失败检查点。合成 SSE 只计模型与工具传输覆盖。正式 cpolar/旧设备授权续期另列，避免将本次 SQLite 回退读回视为设备续期证据。

## Android 已配对隔离夹具

```powershell
./scripts/build_windows_core_kernel.ps1 -EntryPoint test/fixtures/mobile_transport_worker -OutputFile build/stage2-mobile-fixture.dill
node web/e2e/android_paired_acceptance.mjs "$Stage2Release" stage2-android-01 build/stage2-mobile-fixture.dill --stage2 --preflight
node web/e2e/android_paired_acceptance.mjs "$Stage2Release" stage2-android-01 build/stage2-mobile-fixture.dill --stage2
node web/e2e/android_paired_acceptance.mjs --checkpoint stage2-android-01
```

先关闭上一阶段的可见窗口。预检只读取包内制品、原隔离路径和公开证书。运行模式沿用原已配对的 5558、19466 来源和测试 CA，使用候选的程序根与 Web 静态文件、独立 test worker。观察到保留授权建立 HTTPS WebSocket 得到 `transport.json` 后，脚本用包内 CLI 在同根建立新单聊，发送合成 PNG 附件，执行一次真实 `read_file`，核对 Rust 进程的网关连接、计量和持久化历史。合成 SSE 只绑定环回，结束时恢复该隔离根中的网关地址与默认模板工具。

`stage2-cli.json` 记录新会话 ID、发送 ID、唯一标题和附件哈希。只读截取当前 Android 前台的 `android-stage2-session-list.png`，在实际会话列表人工复核 `Stage 2 Android <报告名>` 后才能记录同根 GUI 读回通过。移动端禁止本机 `workspace.show` 事件，启动也没有会话深链入口，因此正文、工具卡和附件在手机中的显示仍待验。原阶段 1D 的会话改名流程仅适用于省略 `--stage2` 的调用。

最后一行仅读取检查点报告中的布尔项和 TLS 阶段状态。核对 `restore-trusted-endpoint` 时依次查看核心身份、worker 所属进程、移动状态、旧设备计数、新端口发布和实际 HTTPS 探测。此前 1D 的第二轮停在该检查点，尚未启动 Android。解码器已处理第一轮 AVD 名尾部 CR。[阶段 1D 原始交接](../2026-12-13-ship-rust-transport-in-windows-shell/phase1-handoff.md#尚待核对)

2026 年 12 月 12 日香港时间，两轮 RC2 实跑均使用 `build/stage2-mobile-worker.dill`。报告位于 `build/1d-transport-discovery/<报告名>`：

- `stage2-android-rc2-01`。原 HTTPS 来源和私有 CA 返回预期响应，桌面状态读到 1 台已有授权设备。5558 已启动，原 APK 未在 45 秒内产生可观测的 WebSocket 101，因此没有进入 CLI 与截图阶段。
- `stage2-android-rc2-02`。核对核心进程归属、数据根和 1 台已有授权设备成功。受信端点恢复超时，原来源及本轮端口文件最后检查未就绪。中继记录 4 次接受预期 SNI 的 TLS 握手、0 次 TLS 错误，没有观测到上游 HTTP 响应。此轮未启动手机，无法取得前台诊断图。

两轮都未确认核心正常退出。清场后核对两轮宿主、worker、模拟器的已知进程及五个固定 TCP 监听均已释放。Android 列表、正文、工具卡及附件的 GUI 验收保持待验。

后续夹具以异步子进程检查 CLI、PID 和 ADB，避免检查期间暂停同一 Node 进程的 TLS 转发。端口记录按本次宿主启动时间检查，诊断区分未写入、旧文件、读写交错和已发布，并记录实际连接上游及 HTTP 状态。APK 到前台后即尝试抓取本地诊断图；失败清场前若仍在前台则再次采集。诊断图只写入系统临时目录，`cleanup.json` 只记录固定采集结果，不附图或请求内容。

`stage2-android-rc2-03` 使用改动后的脚本。受信 HTTPS 恢复，读到同一原来源与 1 台已有授权设备。两次 TLS 均读取到本轮发布端口，上游分别返回 200 和 303，未观测到 WebSocket 请求。当时的前台检查只确认 Activity 已恢复；实际诊断图仍显示 Android 启动画面。清场前再次查询前台失败。此轮没有进入 CLI 和列表验收。核心正常退出及五个监听释放均已确认。此轮恢复成功不足以确认此前失败根因。

在相同命令后加 `--android-diagnostics` 只核对旧授权连接和 Android 前台，不执行单聊发送。私图采集要求启动动画停止、Android 用户解锁、待验 APK 进程存活并拥有真实窗口焦点。报告保留这些枚举、同 PID 的异常类型和 `net::ERR_*` 类别，以及本机转发的 CONNECT 成功计数。

`stage2-android-rc2-front` 同一轮针对 5558 的独立只读查询确认系统启动结束、启动动画停止、用户为 `RUNNING_UNLOCKED`，APK 进程存活且窗口取得焦点。中继仍为桌面探测所得 HTTP 200/303，Android CONNECT 成功计数为 0，未观测到 WebSocket 请求。同一 APK PID 尾部 250 行过滤没有异常类型和 `net::ERR_*`。本轮自动截图条件受 ADB 命令兼容性影响，未取得新图。脚本已改用本轮实测可用的 `dumpsys user` 和完整 `dumpsys window`。未进行发送、重新配对或输入。核心正常退出及五个固定监听释放均已确认。

目前最早有证据的断点位于 Activity 已恢复之后，应用自己的首帧与首次 Android CONNECT 尚未共同验到。两轮是独立观察，不能用后一次焦点倒推前一次截图时间，也不能从零请求推断 TLS 或鉴权有错。新诊断要求应用主窗口有可见 Surface 和 `HAS_DRAWN`，并确认系统 Starting/Splash 窗口已退场后才采集。WebView 只记录同 APK PID 可明确归属的 provider 初始化或 Chromium 日志，缺信号保留 `unknown`。系统若报告同 APK、同 PID 的 ANR 或崩溃，脚本只尝试从系统诊断读取并在私有临时目录保留筛过的 Java 栈帧，报告记录类型和可得性。

只读检验入口为 `node web/e2e/android_paired_acceptance.mjs --android-window-report`，从标准输入读取合成片段或已获授权的窗口诊断，只输出分类。已用合成窗口记录验证区分系统 Splash 和已绘制 Activity，未为这次修改启动 Android。
