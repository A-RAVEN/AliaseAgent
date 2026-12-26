> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> **2026-12-19 范围复核。** 区分 PC、模拟器和实体手机。真实断线及加人已有隔离模拟器证据，原生与实体设备缺口保留。 见[当前任务说明](tasks.md)。以下保留当时的记录。

# Android 移动客户端验收

当前的桌面与 Android 逐项操作及截图见 [GUI 验收清单](gui-parity.md)。

此前的鼠标验收使用原生 Windows 桌面壳和已安装调试 APK 的 Android 15 模拟器，少数较早的桌面操作使用独立桌面 Web 窗口，逐项注明。两端连接同一隔离核心，模型返回可重复的测试回复。模拟器相机扫描桌面生成的配对码，固定测试地址通过本机 TLS 转发。APK 的 SHA-256 为 `8C8F06F8A7F19DA507F53B974A838210D716A7BEC05CC8394FD73CB194D60CC6`。真实手机、真实公网 cpolar 重连和待验的桌面与手机操作仍在清单中。

鼠标复测发现并修正了输入法展开时发送按钮被遮挡、用户消息里的换行被折叠，以及手机成员名单漏显示「已移除」。[键盘遮挡时](evidence/mouse/android-keyboard-prompt-overlap.png) · [修复后带键盘发送](evidence/mouse/android-keyboard-prompt-fixed.png) · [发送结果](evidence/mouse/android-keyboard-send-fixed.png) · [换行修复前](evidence/mouse/android-multiline-sent.png) · [换行修复后](evidence/mouse/android-multiline-fixed.png) · [移除标记](evidence/mouse/android-removed-badge-fixed.png) · [已移除成员的历史](evidence/mouse/android-removed-history-fixed.png)

以下为配对客户端初版的历史验收。历史调试 APK 的 SHA-256 为 `017c7d6e5aa6613032be5c5fcbd581ce09c13d93e261284c9fc62f4703b1d66c`，当时已验证 APK v2 签名。该散列仅标识历史 APK。下述浏览器和 Android 自动回归覆盖基本配对、会话和预览路径。已取得的界面证据与截图以逐项清单为准。

## 当前版本的补充自动回归

独立回环 TLS 夹具的 `mobile browser pairs through TLS` 测试通过。已配对窄屏浏览器从设置进入 Provider 页，读取 Provider 列表并关闭配置页，随后完成原有会话、群聊和授权恢复流程。该运行使用独立的无头浏览器、临时数据库和确定性回复。

## 历史隔离桌面与移动浏览器

设置 `ALIASAGENT_MOBILE_BROWSER_TEST=1` 后运行当时的移动端集成测试（原命令见提交 `504792b`），6 项通过。测试使用临时数据库、回环 TLS 网关和确定性回复，桌面及窄屏移动界面使用两个独立的 Edge 浏览器上下文。

- 桌面面板生成二维码，移动浏览器读取对应链接并完成一次性配对。匿名文件读取遭拒。
- 移动浏览器新建单聊并发送消息，桌面同步出现会话和标题，当前群聊及未发送草稿仍在。桌面新建群聊后，移动浏览器同步出现会话。
- 移动浏览器发送单聊消息并收到文件工具调用和回复。在群聊中点名成员发言，打开群消息里的 Markdown 引用并核对文件内容。两端同步群主和工作目录。
- 移动浏览器从首页恢复会话，临时离线后续期成功。桌面撤销设备后，移动浏览器回到配对页面。

## 历史 Android 模拟器

使用 Windows Android Emulator 36.5.11 和 WHPX，启动独立 AOSP API 35 x86_64 虚拟设备，系统为 Android 15，WebView 为 124.0.6367.219。

同一隔离核心分别连接桌面 Edge 和安装了调试 APK 的 Android WebView。测试 APK 将桌面二维码中的一次性邀请传给应用的扫码结果回调。原生应用校验地址，WebView 使用测试证书通过 HTTPS 完成真实网关配对。测试证书仅在该虚拟设备内受信，系统名称映射和 ADB 转发将请求送到隔离核心。此轮模拟器测试覆盖扫码结果后的流程，未涉及相机识别。

- 聊天就绪后应用保存已验证地址，设置中未发现一次性配对码。
- Android 新建单聊并发出消息，桌面同步会话和标题，原群草稿保留。桌面新建群聊后，Android 同步会话。两端验证群主和工作目录同步。
- Android 单聊收到工具调用和回复，群聊点名成员发言并打开 Markdown 文件引用。Android 系统返回键关闭预览，回到群聊。
- 清除短期会话 Cookie 后，从同一首页恢复聊天。强制停止应用进程再从普通启动入口打开，应用使用已保存入口和授权恢复到就绪状态。桌面撤销设备后，原生页面显示「需要重新配对」。
- 两端呈现同一条群消息和回复。[桌面截图](evidence/desktop-group.png) · [Android 模拟器截图](evidence/android-emulator-group.png)

复测步骤

1. 构建当前前端和 Android 测试包。在 Windows 运行 `android\gradlew.bat -p android :app:assembleDebug :app:assembleDebugAndroidTest`。在专用 AOSP API 35 x86_64 模拟器中安装 `app-debug.apk` 和 `app-debug-androidTest.apk`，后者需要 `adb install -t`。重复测试前清除该模拟器中的 `com.aliasagent.mobile` 应用数据。
2. 在仓库外生成临时 CA，并签发含 `DNS:aliasagent-fixture.cpolar.cn` SAN 的服务器证书。将服务器私钥保存为 `fixture.key`，证书保存为 `fixture.crt`。用 `openssl x509 -subject_hash_old -noout -in ca.crt` 取得 Android 信任库文件名，按 `<hash>.0` 保存 CA。
3. 仅在专用模拟器上运行 `adb -s <serial> root`。将 `/apex/com.android.conscrypt/cacerts` 复制到 `/data/local/tmp` 下的测试目录，加入 CA 文件，并设置目录权限为 0755，证书权限为 0644，所有者为 root，SELinux 上下文为 `u:object_r:system_file:s0`。在 init 和 zygote 的挂载命名空间中用 `nsenter --mount=/proc/<pid>/ns/mnt -- mount --bind <测试证书目录> /apex/com.android.conscrypt/cacerts` 生效。使用相同方法将含 `127.0.0.1 localhost aliasagent-fixture.cpolar.cn` 的临时 hosts 文件绑定到 `/system/etc/hosts`。
4. 将证书和私钥所在目录设为 `ALIASAGENT_ANDROID_FIXTURE_TLS`，模拟器序列号设为 `ALIASAGENT_ANDROID_SERIAL`。设置 `ALIASAGENT_MOBILE_BROWSER_TEST=1`，运行当时的移动端集成测试（原命令见提交 `504792b`）。测试自动创建并清理 ADB 转发。可选环境变量 `ALIASAGENT_ANDROID_EVIDENCE` 指定配对完成后的截图目录。

## 历史原生异常路径

- 在该独立模拟器中首次点扫码才出现 Android 相机权限提示。首次拒绝后可重试，再次拒绝后可进入系统应用设置。通过该入口授予相机权限后，扫描页成功打开模拟摄像头，点「取消扫描」回到原页面。
- 关闭测试网关，冷启动保留原地址并显示「暂时连不上电脑」和重试按钮。首次连接不可达的候选电脑不会写入已连接地址。已配对时扫描另一台证书无效的测试电脑，出现「返回原电脑」，已保存的入口仍为原地址。
- 使用模拟器回环 HTTPS 验证主框架。证书无效时显示证书错误；跨域重定向被拦截并提供重试；仅子框架具备就绪标记时，壳保持连接中直至超时。地址单元测试覆盖本地文件、异常端口和外部来源导航。

## 群聊模型交卷的已知问题

隔离 Android 验收中，模型连续以合法的 Anthropic `end_turn` 结束，只返回正文，未提交本轮所需的结构化工具调用。普通成员使用 `group_react`，群主使用 `group_route`。核心按群聊规约追加单句提醒后继续请求，现场观察到至少 153 次请求，使用可见窗口中的「取消反应链」结束。夹具改为按请求内的工具定义返回有效 `tool_use` 后，点名群聊通过。持续纠正规则见 [普通成员纯文本纠正](../../../specs/agent-group-chat/spec.md#scenario-group_react-纯文本轮收到一句话提醒)和[群主纯文本纠正](../../../specs/agent-group-chat/spec.md#scenario-纯文本轮得到一句话提醒)。

这条已知问题对应有正文且正常结束的流。没有可识别内容、没有正常结束事件等无效 SSE 走模型响应错误路径，分别记录和验证。

## Android 真机

真机侧载、相机扫描、固定域名重连、输入法、系统返回、锁屏恢复、断网及授权撤销仍待验证。
