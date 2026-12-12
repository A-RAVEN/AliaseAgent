# 桌面预览夹具

原端口 57814 继续供其它用例使用。预览目录夹具独立运行在 `http://127.0.0.1:64596`，虚拟 Key 为 `qa-loopback-demo`。桌面通过设置新建测试 Provider 和模板，选 `qa-chat-vision`，按需勾选下表工具。生图工具从该 Provider 选 `qa-image-catalog`。在自建单聊中打开「工作路径」，选择 `E:\Projects\AliasAgent\build\paired-preview-workspace`，然后在普通输入框发送相应标记。工具调用与结果经过真实业务。下列是样例入口，界面结果以实际鼠标操作和截图为准。

| 编号 | 发送或操作 |
| --- | --- |
| V01 | 开启 `read_file`，发送 `[qa-preview:thought]`，在 1.6 秒内可尝试展开流式思考，完成后再展开工具参数及真实读取结果。 |
| V02 | 开启 `run_command`，发送 `[qa-preview:command-ok]`，等待四秒的真实命令运行并查看成功输出。另发 `[qa-preview:command-fail]`，核对真实退出码 7 和失败输出。 |
| V03 | 开启 `read_file` 和 `edit_file`，确认工作路径指向上述隔离目录，发送 `[qa-preview:edit]`。同一轮先读文件再编辑，展开工具卡查看在 `qa-preview-edit.txt` 的两处真实改动。该文件首次执行后包含新值，重复验收先在隔离副本恢复旧值。 |
| V04/V05 | 发送 `[qa-preview:references]`，按消息中的「合成验收简报」「源码第 80 行」「合成 HTML 看板」分别点击。核对 Markdown、行定位和 HTML 渲染，逐次关闭返回聊天。 |
| V06 | 在同一条消息里对一个有效引用和「待恢复文件」分别选择复制路径，粘贴到临时文本输入框核对。 |
| V07 | 先点击「待恢复文件」观察失败。在 Windows 文件管理器打开隔离工作目录，将 `qa-preview-pending.ready` 复制为 `qa-preview-pending.txt`。回到原预览点「重试」，核对显示 `QA_PREVIEW_RECOVERED`。 |
| V08 | 开启 `generate_image` 和测试生图模型，发送 `[qa-preview:image]`，点真实工具生成的缩略图并返回。原生附件与工具生成图分别记录。 |
| V09 | 丢失附件必须由隔离环境真实触发。上述模型不会伪造图片 ID 或污染正在用的会话。V07 的文件失败单独记录。 |
| S21 | 只有真实模板声明了当前不可用的工具才会触发发送前提示。此时点击「换模板」，选刚建立的健康模板，再通过正常输入发送 `[qa-preview:recovered]`。模型层不生成或模拟该预检提示。 |

可重新启动夹具时用 `node web/e2e/provider_catalog_fixture.mjs 64596`。不要用正在服务其他验收的端口。

Android 后续从 Provider 设置接入了另一个目录夹具 `http://127.0.0.1:64597/alternate`。复现时可用 `node web/e2e/provider_catalog_fixture.mjs 0` 启动当前源码，填终端打印的环回端口。在 S16 中发 `[qa-preview:stream]`，该模型约每 900 ms 发出一段正文，共 16 段。旧的 64596 进程只产生一个文本片段；检查手机分段显示时要使用带此模式的进程。

S21/S22 使用独立历史夹具时，从仓库根运行以下命令。可选三个参数指定 Rust 可执行文件、Dart VM 与正式入口内核。本脚本仅在新建隔离根放入旧格式模板和历史会话；不接触上述仍在验收的核心。用输出 URL 在可见客户端点击「历史模板缺工具验收」及实际警告的按钮。

```powershell
node web/e2e/missing_tool_gui_fixture.mjs http://127.0.0.1:64596 $core $vm $kernel
```

## 附件故障、真实浏览器与长历史夹具

运行 `node web/e2e/advanced_desktop_fixtures.mjs $core $vm $kernel` 会开启独立、随机端口的桌面 Web 测试实例。启动检查中的历史记录为写入隔离 SQLite 的合成素材，浏览器状态和图片 HTTP 404 由实际业务读取。本模式不启动或修改移动隧道。

- V09 在「验收附件 · 实际缺失」观察同一图片重试仍失败。只在该夹具的控制台输入 `restore-image`，再回原消息按「重试」。这是将同一份合成 PNG 归还到隔离数据根，不伪造响应。
- V10 在「验收浏览器 · 打开本机页」正常发送 `[qa-preview:browser]`。该夹具只传一个固定环回地址给真实 `browser_navigate`。工具目录就绪后可从工具区打开预览，核对标题和内容。若浏览器工具尚未注册，等待探测更新后重新打开页面。
- V11 在 V10 的真实浏览器工具执行完成后，向同一个隔离夹具输入 `restart-browser`。从打印的新地址打开同一会话，点击保留下来的历史工具卡「看页面」，核对真实旧上下文已关闭时的可读错误。此时不要重新发送浏览器命令。
- S25 打开「验收长单聊 · 160 条」后向上滚轮翻页，点回到底部。G28/G33 打开「验收长群聊 · 甲与乙」，分别上翻公开时间线和甲乙成员记录，再切回核对位置和私有行归属。
- 在普通单聊发送 `[qa-preview:stream]`，控制模型每 900 ms 发送一个真实 SSE 文本增量，共 16 段。

## 经真实 Android 配对使用高级夹具

复用本轮验收 APK 已信任的 CA 与证书，按测试指南设置 `ALIASAGENT_ANDROID_FIXTURE_TLS` 并编译专用 test worker。Rust 主机与配对 fixture worker 均显式传入：

```powershell
./scripts/build_windows_core_kernel.ps1 -EntryPoint test/fixtures/mobile_transport_worker.dart -OutputFile build/advanced-paired/worker.dill
$advancedWorker = (Resolve-Path build/advanced-paired/worker.dill).Path
node web/e2e/advanced_desktop_fixtures.mjs --paired-fixture=19448 $core $vm $advancedWorker
```

实际配对 URL 仍是 `https://aliasagent-fixture.cpolar.cn`。19448 是 Windows 环回 TLS 后端端口，由设备上已获准的测试转发映射 `aliasagent-fixture.cpolar.cn:443` 至其上。原生入口只接受标准 HTTPS 端口，二维码不要含 `:19448`。该命令不切换设备代理，不使用 19443，也不改既有设备或核心配置。两个使用同一 hostname 的后端有各自的设备授权，不能共用已存 cookie。

## Android 预览与失效模板补充入口

沿用上方的 Rust、Dart VM、移动验收 worker 参数和有效测试 TLS 目录。使用独立端口启动补充入口。

```powershell
node web/e2e/advanced_desktop_fixtures.mjs --paired-fixture=19455 --mobile-supplement $core $vm $advancedWorker
```

仅在准备切换手机测试时，把其专用测试转发由标准 HTTPS 端口映射到 19455。从脚本输出的本机桌面打开「移动访问」，启用并正常生成新二维码；在独立 Android 验收应用打开「换电脑」并实扫。手机使用新配对授予的权限。

| 项目 | 正常界面路径 |
| --- | --- |
| V03 | 打开「验收预览 · 大差异与损坏 HTML」，发送 `[qa-preview:edit]` 查看两处小改，另发 `[qa-preview:large-edit]` 产生 24,000 次替换。大编辑可能阻塞 Dart 业务心跳，等原轮恢复后核对工具卡和差异省略提示。 |
| V05 | 发 `[qa-preview:html-damaged]`，点击回复的文件引用，观察 UTF-8 错误。让夹具终端执行 `restore-html`，在原预览内点重试，再点「二月」。正常对照可用 `[qa-preview:references]` 的 HTML 看板链接。 |
| S26、S30 | 打开「验收用量 · 旧快照缺少拆分」并发送普通文字。查看用量提示和未绘制占用环的解释，同轮可观察缺少 `description` 的技能诊断。仅这一会话的移动连接省略旧版用量拆分。 |
| S21、S22 | 先在「验收缺工具 · 换模板」由提示切换到 `general` 并验证发送。另在「验收缺工具 · 编辑模板」从提示打开编辑器，移除无效工具、添加 `read_file`，保存后在原会话验证发送。两会话原先共用同一模板，先切换再编辑，可分别保留两个入口。 |

## N05/N06 两台独立测试电脑

两台测试核心各用新数据根和自己的设备授权。只给双域独立验收 APK `com.aliasagent.mobile.acceptance.dual` 增加测试 CA，精确作用于 `aliasagent-fixture.cpolar.cn` 和 `aliasagent-fixture-second.cpolar.cn`，不继承到子域名。两张 TLS 叶证书各自仅有一个 SAN。原单域验收包、普通调试和发布 APK 保持原来的信任范围。

```powershell
$dualTls = & ./scripts/new_mobile_acceptance_tls.ps1 -TwoOrigins
$dualWorker = 'build/rust-worker/mobile-two-origin-fixture.dill'
./scripts/build_windows_core_kernel.ps1 -EntryPoint test/fixtures/mobile_transport_worker.dart -OutputFile $dualWorker
./android/gradlew.bat -p android :app:assembleAcceptanceDual "-PaliasagentDualAcceptanceCa=$dualTls/ca.crt" --offline
```

在各自终端设置 TLS 目录并启动。继续使用上文的 Rust 宿主 `$core` 和 Dart VM `$vm`。两台 Windows 产品页面的本机地址各由终端输出。

```powershell
# A
$env:ALIASAGENT_ANDROID_FIXTURE_TLS = $dualTls
node web/e2e/advanced_desktop_fixtures.mjs --paired-fixture=19461 $core $vm $dualWorker
# B，另一个终端
$env:ALIASAGENT_ANDROID_FIXTURE_TLS = Join-Path $dualTls 'secondary'
node web/e2e/advanced_desktop_fixtures.mjs --paired-fixture=19462 --second-paired-origin $core $vm $dualWorker
# 专用测试设备代理，第三个终端
node web/e2e/dual_mobile_tls_proxy.mjs 58919 19461 19462
```

仅在可丢弃的独立验收设备上使用双域 APK 与已授权的环回代理转发，例如把设备 `127.0.0.1:58919` 经该设备的独立 reverse 转发到主机同端口。使用设备隔离网络约束阻挡直连公网。代理把标准 HTTPS CONNECT 的两个精确主机名分别转给 A/B，对其余主机和端口返回 403。不得把代理设置应用于仍在运行其它验收的设备。

1. 打开 A 的实际桌面产品，启用移动访问并生成新二维码；在双域 APK 使用原生相机扫描，核对「配对验收 · 电脑 A」和其桌面设备列表。二维码不含后端端口，活码不进入证据。
2. 先验证 N06。让已配对设备停在 A，从 B 的实际产品页签发新的 B 邀请。只在代理终端输入 `block-secondary`，通过原生「换电脑」扫 B 新码，看到连接失败后实际点「返回原电脑」，核对 A 的会话和原授权仍有效。此故障只发生在专用代理，B 的本机 TLS 健康检查继续可用。
3. 输入 `allow-secondary`，启用 B 的测试设备访问。验证 N05 时从 B 的实际产品页再签发新码，通过「换电脑」实扫并看到「配对验收 · 电脑 B」。B 的桌面设备列表也应读回相应授权。

本机验证覆盖两个实际 TLS 前端的正确 SAN、交叉 SAN 与缺少 CA 的拒绝、非目标 CONNECT 拒绝，以及只中断 B 后 A 仍可用。Android 原生地址单元测试覆盖两域是独立来源、拒绝非标准端口和跨来源配对导航。APK 资源检查显示双域包有两个域、单域包只有一个域，普通调试及发布包均没有测试 CA 和测试网络配置。原生实际双端扫码与返回流程另由真鼠标验收。

用打印的桌面地址进入「移动访问」，开启并生成二维码；用专用 Android 验收 APK 的实际扫码入口连接。完成配对后，两端分别从界面进入长单聊、长群聊、附件故障或浏览器会话；单聊普通输入框可发送上节的 SSE 与引用标记。测试证据只截配对后的界面。

## 移动 HTTP 连接空闲期限

从仓库根执行下列命令。`$core` 和 `$vm` 指向待验 Rust 主机及 Dart VM，`$mobileWorker` 指向以 `test/fixtures/mobile_transport_worker.dart` 为入口编译的 test worker。此模式复用严格本机 TLS、一次性合成配对和关停逻辑，走候选二进制实际的 120 秒空闲期限。一个 HTTP 连接等待首个请求，另一个完成 GET 后等待下一次请求，同时在同一已配对的 WebSocket 上定期检查 ping。超时释放后，再检查原 WebSocket 仍可用、新 HTTPS 请求成功。普通配对回归无需增加这两分钟。

```powershell
node web/e2e/paired_mobile_transport.mjs --http-idle-probe $core $vm $mobileWorker
```

## Android 首次配置与发送回执

2026-12-12 重编的 Windows 候选用于 W01、W02–05 和 S20。SHA-256 如下。

| 文件 | SHA-256 |
| --- | --- |
| `build/mobile-edge-review-target/debug/aliasagent-core.exe` | `407212873F93C7BF381AFD9C6AA1BAFFFF9B218DFB41E2D10F1FBDF9004D91AB` |
| `build/rust-worker/android-final-acceptance.dill` | `93F31BD8C8C699CF61FD434D59A2E5D374AFB1B342AA5F635F78671E0CCF7D56` |
| `dartvm.exe` | `7BC22F7F156B34F00D5060EE96607FEF7E7CEBF76EC1F4F2CAA529FEDEC3FEC9` |

按本页前述配对信任设置运行 `paired_mobile_transport.mjs`，分别使用 `--wizard-fixture=19450`、`--wizard-fixture=19451` 与 `--fault-fixture=19452 --android-send-faults`。W01 和 W02–05 每次启动使用独立数据根，并断言核心配置缺失、隔离 Codex 夹具可探测。桌面产品入口和隔离邀请页会打印环回地址，打开邀请页才签发一次性测试邀请。浏览器和截图中避免保留配对 URL 片段。Android 继续使用既有验收域名和固定 CA，将该域名的设备测试映射指向本轮相应 TLS 端口。各实例控制台输入空行可正常退出。

W02–05 可另起 `node web/e2e/provider_catalog_fixture.mjs 0`，把命令打印的环回 URL 填入向导。测试目录接受 `qa-loopback-demo`，错误值返回 401，原路径与 `/alternate` 的正确凭据返回 200。该 provider 可使用 Ctrl+C 退出。

S20 在 Android 同一单聊添加合成附件后，分别发送三个不同的正文标记。

- `[qa-send:busy]` 首包不转发并返回明确的受理前拒绝，点击「重试原消息」后在真实核心执行。日志对照同一提交标识和附件列表是否保留，日志中不打印提交 ID 或附件路径。
- `[qa-send:before]` 在提交去往真实核心前断开。手机已提交给传输层，查询 `unknown` 时界面保持「送达待确认」。
- `[qa-send:reply]` 真实核心成功响应后才移除回复并断线。重连核对原提交只落一条，随后输入的草稿仍保留。

三套入口在启动后以固定 CA、域名和环回映射实际探测 `GET /pair` 为 200，匿名 `/ws` 为 401；启动检查未签发邀请码，也未更改 Android 用户设置。

## Windows 远程撤销与关停传输探针

`--fault-fixture=19453 --desktop-close-probe` 启动单独配置好的隔离核心，控制台显示产品桌面地址。打开桌面地址的 `/mobile-access` 管理页面，在控制台输入 `watch-windows` 后出现「Windows 浏览器」测试行。对应真实 TLS WebSocket 建连并通过 `core.ping` 后，只记录探针序号与关闭码。撤销前等待探针就绪，鼠标撤销后读关闭码；再次执行命令重新配对。观察关闭远程访问时先保留连接，鼠标关闭并读码，再由桌面重新开启。

此探针以进程内环回解析加固定 CA 完成真实配对。独立 Windows IAB 缺少此测试域名的私有路由及 CA 信任，因此该工具只提供 M11/M12 的传输侧证据。M08 的实际浏览器配对链接和 M11 的浏览器扫码恢复仍要靠拥有受控私有路由、浏览器信任且隔离的真实客户端验收。

## 手机断网期间的流式回复

在 `advanced_desktop_fixtures.mjs --paired-fixture=19466 --mobile-supplement` 的会话里发送 `[qa-preview:stream]`，可以观察分段回复。在该夹具控制台输入 `offline` 会主动断开当前手机转发连接并拒绝后续连接；输入 `online` 恢复。电脑端与模拟模型在断网期间继续运行，便于从两端核对返回后的交付次数。验收 APK 所含的测试 CA 必须与该进程使用的 TLS 目录匹配。

## 群成员暂停、重试和结束

配对传输脚本接受 `--group-recovery`。以两位普通网关成员和一位网关群主执行，复核成员通过 `read_file` 读取工作目录中的合成文件 `qa-group-review.txt` 并交付。值班成员先用尽自动纠正次数。独立协议验收在同一发送回执上断线再连、提交原纠正动作，并核对已成功成员的文件读取与公开交付各一次。

鼠标验收可组合 `--fault-fixture=19454 --group-recovery`。进入「群组验收 · 重试与结束」，分别发送 `[qa-retry:pc-g34] 请群主派工，请复核成员读取并交付。` 和 `[qa-end:pc-g35] 请群主派工，请复核成员读取并交付。`。等复核成员交付、值班成员暂停，再分别点重试或结束。手机用独立的 android-g34、android-g35 标记，并等前一轮结束后再发下一条。
