# 阶段 1D 验收驱动

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

## 正式包与同根回退

使用已记录 SHA 的 1.1.0 独立发布目录以及本轮完整候选目录。结束其它验收实例后，从仓库运行一次。报告名须全新，端口须空闲。

```powershell
node web/e2e/windows_release_rollback.mjs "$PreviousRelease" "$CandidateRelease" release-run01 55264
```

驱动验证清单，对独立发布目录副本设置禁止写入 ACL，从无关工作目录和仅含系统目录的 PATH 启动。三段均用同一个合成 `USERPROFILE` 下的 daily 数据根。旧版首次配置走 `config.save` 和 `template.save`。候选用 `agent.send` 经环回合成网关执行一次真实 `read_file`，通过 `session.rename` 和 `workspace.show` 显示同一会话。回退到旧版后读取同一对象、消息和附件，并再次用管理 CLI 改名。网关与管理 CLI 异步执行，测试工作区仅预置合成文本。

管理 CLI 的环境参数放在子命令之前。非空参数以 UTF-8 JSON 对象写入标准输入；空参数可用 `--empty`。当前生产入口的示例：

```powershell
& "$CandidateRelease/aliasagent.exe" --profile daily --port 55264 call core.ping --empty
& "$CandidateRelease/aliasagent.exe" methods session.rename
& "$CandidateRelease/aliasagent.exe" methods template.save
```

CLI 调用需继承驱动所用的隔离 `USERPROFILE`。确认可见的候选窗口已显示目标会话与工具结果且没有私密内容后，输入 `CAPTURE` 保存指定 PID 的实际窗口截图。报告在 `build/1d-transport-discovery/<报告名>`。每段调用 `core.shutdown` 并检查宿主、worker、端口和文件锁释放，再清理该段所属的壳进程。这里记录的是 CLI 正常关停核心与所属壳进程清理，托盘退出另列。

候选壳运行时，驱动在进程内读取 `core.vmuri`，校验同包 worker 的实际 PID、认证环回监听和 `getVM`，并验证去掉认证路径后无法得到 VM 结果。关停后核对诊断文件和端口释放。报告仅保留布尔判据与原有进程身份。串行自检使用临时根和默认健康选项。

### 关停超时取证

正式壳的正常关停与无窗口自检共用取证路径。退出预算内未确认宿主和 过渡版业务进程 均退出时，在强制清理前用本次 Job 内仍存活进程的已验证句柄写线程栈 minidump。宿主先退出时仍检查 worker。自检两次关停都采用这一判据，即使没收到 ACK 也会等待退出并在超时时取证；收到 `{ok:true}` 的超时单列为 `shutdown-acknowledged-exit-timeout`。

壳日志输出 `关停超时证据` 路径。目录位于系统临时目录的 `AliasAgent-shutdown-*`，自检清理数据根后仍保留。该目录下的 `incident.json` 记录 PID、角色、观察到的存活状态、环回监听及文件锁探测、dump 文件名和失败时可用的 OS 错误码。端口探测只描述当时是否在监听。取证错误仍进入清理。二进制转储只留在本地受控证据目录。

定向测试 `ShutdownTimeoutEvidenceTests` 用当前测试独立创建的无窗口 Windows 进程，验证关停已应答后超时、宿主先退出、无应答且宿主转储单独失败三种情况。真实 dump 校验 MDMP 头、目录和线程流，并核对所属进程最终退出。

### 禁用 VM service 的独立测量

在上一实际实例退出后，复用同一候选包的 Rust 宿主、旧虚拟机 和生产 kernel。用另一空的验收数据根及专用端口，合成配置只提供启动健康设置 `{"core":{"health":{"vm_service":false}}}`；可先放一份无真实地址的占位 `core.vmuri` 核对清除。这个启动选项目前没有公开管理 CLI 写入口。由同包 CLI 以 test profile、显式配置路径和专用端口执行 `call core.ping --empty`，核对 worker PID、无 worker TCP 监听、无 `core.vmuri`，再 `call core.shutdown --empty` 并核对退出和锁释放。该测量可放在三版驱动的默认自检与候选可见轮次之间，或待三版全数退出后串行执行。

独立调用 Rust 宿主时，沿用发布壳的 VM 参数顺序：`--worker "<包内 原虚拟机程序>" --worker-arg=--no-dds "--worker-arg=<包内生产 kernel>"`。包内 VM 直接提供经认证的静默诊断服务。健康开关由生产 worker 读取，`--no-dds` 本身不启用诊断服务。

## 发布壳入口冲突

脚本只测正式发布壳新增边界。端口用例由本轮的独立 TCP 响应器占用环回端口，正式壳应在派生 Rust 前拒绝启动，原监听仍返回自身标记。数据锁用例由本轮独立文件句柄持有合成 dev 根的 `core.lock`，同包 Rust 启动生产 过渡版业务进程 后应在打开数据库之前被拒绝。两个用例采用不同的临时合成家目录与基于数据根区分的 dev 壳实例标识，避开 daily 固定的桌面互斥体。分别检查原持有者保留、临时壳和 Job 收尾、环回端口释放，锁用例另检查最后可重新加锁。文件只验证锁争用，旧核真实逐版读写由前述回退驱动验证。

```powershell
node web/e2e/windows_release_startup_conflicts.mjs "$CandidateRelease" release-conflict-01 --preflight
node web/e2e/windows_release_startup_conflicts.mjs "$CandidateRelease" release-conflict-01 both
```

第一行仅校验制品路径和哈希。第二行串行开启两个正式壳启动失败场景，每次只保留一个本轮创建的壳。正常错误对话框按该壳 PID 与 EXE 只读抓图，随后通过自建进程句柄结束本轮错误窗。此处无鼠标、键盘或窗口消息输入，壳的正常错误退出码不计入覆盖。结果在 `build/1d-transport-discovery/<报告名>`，截图需离线确认；`port`、`lock` 可单独选择。1A 的宿主 bind 冲突、1C 的远程协议恢复和源码组件测试无需为本项再运行。

## 同壳长时传输夹具

```powershell
$env:ALIASAGENT_1D_FIXTURE_SHELL = "$SourceShellExe"
$env:ALIASAGENT_1D_RELEASE_CLI = "$CandidateRelease/aliasagent.exe"
node web/e2e/paired_mobile_transport.mjs --shell-liveness "$CandidateRelease/core/aliasagent-core.exe" "$CandidateRelease/core/原虚拟机程序" "$FixtureWorkerDill"
```

源树壳须支持标记的 test 根及测试 worker。驱动开一个测试壳，默认本机业务端口 55265，可用 `ALIASAGENT_1D_SHELL_PORT` 指定其它空闲端口。该轮使用隔离 TLS 与受控工具，记录持续时长、首请求与 keep-alive 的空闲关闭、原已配对 WS 业务心跳、另一设备断线期间的群交付、续期后与同发送 ID 的 CLI 比对，以及大编辑期间分别测得的握手和业务响应。该轮是本地传输协议证据。正式包旧授权回退、Android 可见截图、无 SDK 的干净 Windows x64 均需各自的实测证据。

## Android 同根 CLI 读回

复用 1C 已配对的 `rustmobile:5558` 和 19466 来源。它的 test 数据根为 `%TEMP%/aliasagent-advanced-preview-n6Bk4l/data`，管理入口使用 55224，已有标记会话为 `fixture-origin-marker`。保留该 AVD 的现有应用数据，用原验收 APK `com.aliasagent.mobile.acceptance` 及隔离 DNS/CONNECT 代理，经 `aliasagent-fixture.cpolar.cn:443` 到 19466。Android 验收包继续精确验证该域及原测试 CA。只读检查已确认现存公开 CA 与数据根相同、叶证书的 SAN 精确匹配、签名与有效期正确。已有设备授权只随原 API 来源及原数据根使用。[1C 读回证据](../2026-12-12-host-paired-mobile-transport-in-rust/remaining-checks.md#android-已配对客户端)

退出 Windows 可见验收窗口并检查原核心已释放，再由验收操作者串行启动该测试后端和单个 Android 窗口。候选 Rust 宿主可使用发布包 EXE，业务由 test 专用 worker 驱动本地 TLS。启动时为该次核心设置唯一 `ALIASAGENT_LAUNCH_ID`。正常启动验收 APK 并确认旧配对已恢复，保持普通会话列表前台。由正式包的管理 CLI 发起改名，收集脚本本身无需重启或修改任何设备。

```powershell
node web/e2e/android_paired_acceptance.mjs "$CandidateRelease" android-1d-01 "$FixtureWorkerDill" --preflight
node web/e2e/android_paired_acceptance.mjs "$CandidateRelease" android-1d-01 "$FixtureWorkerDill"
```

单入口要求已有本机 ADB 服务以及已释放的 5558/5559、55224、19445、19466 和专用 DNS。第一行仅校验文件和公开证书。实际运行用同包 Rust 宿主和 VM、独立测试 kernel 及原有 Android 授权，在观测到严格 TLS 上的 WebSocket 101 后，无交互驱动一次 CLI 改名并采集前后 PNG，之后只关闭本次所属夹具。产物留在忽略目录，视觉结果标为待审核。归档前需核对两张截图中的同一会话行分别呈现旧名和新名，且没有邀请、凭据或私人内容。若已由操作者独立启动夹具，可直接调用下面的采集部分。

```powershell
node web/e2e/android_paired_cli_readback.mjs "$CandidateRelease/aliasagent.exe" android-1d-01
```

脚本要求已有 ADB 服务，核对固定 AVD、验收应用前台、原隔离数据根与核心启动标识。确认画面无敏感内容并显示合成旧标题后，输入 `READY` 保存前图并向同一会话发出一次 CLI 改名。Android 实际列表更新后输入 `CAPTURE` 保存后图。报告仅包含合成会话、CLI 制品身份和截图摘要，保存在 `build/1d-transport-discovery/<报告名>`。未显示结果时结束并保留未取得截图的记录，改名无需重发。原 1C 的启动辅助位于 `build/cli-gui-proof-b7566878/android-proof.mjs`，它包含自己的进程启动与关停及一次性旧标题断言，本次收集步骤使用上述独立入口。

## 正式包回退中的已有移动设备

正式包的移动入口通过其生产 cpolar 客户端和正常 HTTPS 信任建立连接。与正式回退一起覆盖已有设备，需要一套获授权的合成验收账户、两版均可访问的同一个预留 HTTPS 来源，以及由正式前版在合成 daily 数据根创建的设备授权。连续阶段保留完全相同的数据根和来源，先核对前版已能续期，再依次在候选、前版续期并读回同一合成会话。每次先确认退出、端口和锁释放。协议客户端可以在同一进程内持有设备 cookie，仅记录续期 HTTP 状态、读取结果及回退后新增写入，避免把 cookie、邀请码或会话令牌写入磁盘或日志。若用普通 Android 客户端核对，在每段阶段继续使用原应用状态与同一受信来源。

已有 19466 授权属于隔离 test worker 及私有 CA。独立的 1.1.0 发布包及候选生产 worker 在合成 daily 根没有该 test worker 的 CA 注入，设备授权亦不跨数据根。没有专用且已授权的生产 HTTPS 来源时，正式回退里的设备续期保持待验。[独立 test 根上的续期与持久化流程](../../../../web/e2e/paired_mobile_persistence.mjs)可作为传输机制证据，正式回退的配置、会话与附件则由前述正式包驱动核对。
