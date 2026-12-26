# 4.3 群聊工作授权双端验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-13。Windows 原生窗口与已配对的 Android 模拟器依次读取同一份实验数据库。四项均按群 ID、clientSendId、userSeq、最终状态和停止原因核对。每组使用一次 CLI 导航，截图只覆盖当时屏幕可见区域。任务执行和权限判定的证据见[原实验](../verification.md)。

| 场景 | Windows 桌面可见内容 | Android APK 可见内容 |
|---|---|---|
| 无人认领 | [丙发布、系统通知失败](desktop-failure.png) | [相同编号的 settle → failed 和 unclaimed](android-failure.png) |
| 正常交付 | [丙发布、甲认领、提交及确认行](desktop-success.png) | [丙确认完成及 code.txt 的核验说明](android-success.png) |
| 删除旧任务 | [两项发布、旧项删除、新项认领](desktop-delete.png) | [新版确认完成、丙汇报旧项删除及新项验收](android-delete.png) |
| 失败后接管 | [甲认领并报告失败、丙重开](desktop-recover.png) | [丙汇报同一编号两次执行和最终验收](android-recover.png) |

Android 的删除、接管总结是成员原文。对应的工作事件、执行编号和终态由 CLI 及持久化记录独立核对。工具栏的失败次数统计单次工具调用，群任务结果以回执为准。

## 同根核对

使用 `E:\AliasAgent-closure-20261213-2151\closure.db` 备份的独立副本，两端的实际数据根均为 `%TEMP%\aliasagent-qa43\aliasagent-test-work`。使用仓库既有测试配对配置。没有重新发送消息。两端退出后只读检查原备份和验收数据库，完整性均为 ok。按 rowid 比较，73 条消息、4 条工作、17 条工作事件、14 条审计、4 条派工和 4 条发送回执逐行一致。

使用 `aliasagent --profile test --port <端口> call group.task.get`，按[请求清单](receipts.json)传入 groupId 和 clientSendId，随后用同一 CLI 的 `workspace.show` 传入 target=group 和对应 id。逐项核对[桌面回读及公开工作事件](desktop.jsonl)、[Android 回读](android.jsonl)及[认领与执行编号](claims.json)。八张原图的 SHA256 均与记录一致。

## 发现和修复

[第一次桌面采集](before-attribution.png)显示序号 25 的系统结算消息带着用户头像。该行在回执中是 assistant，author 为空。群时间线曾只按作者是否为空判断用户。修复后将无署名的 assistant 消息显示为独立的系统通知，用户消息和成员消息保持各自的头像。两端均核实该行显示系统通知。群视图 26 项、导航协议定向测试和 TypeScript 检查通过。

## 构建和现场

- 桌面使用 Windows Debug 壳和本次 Rust Debug 核心及 CLI，端口 49173。[首次窗口](before-desktop.json)与[修复后窗口](desktop.json)均使用 capture_windows_release_window.ps1 只读采集。同一构建的四个群共用窗口 53112，未最小化。参见[制品和原始副本哈希](artifacts.json)、[修复后的 Web 哈希](web-after.json)。
- Android 使用已有 rustmobile AVD，5558，APK com.aliasagent.mobile.acceptance 1.0.0 (1)。宿主与 CLI 来自 Windows 1.6.0-rc.7，工作进程由当前源码加 mobile-fixture 构建。测试配置仅在配对验收构建中把本机 CLI 的群导航通知送到有效配对连接，Web 使用 paired-acceptance 模式。正式构建继续忽略远程导航。没有使用浏览器控制或 ADB 输入。仅在同一 APK 处于前台、窗口已绘制且进程身份稳定时使用 screencap。
- 首次 Android 宿主绑定 55224 后，工作进程发现 Web 目录不在指定程序根的 web/dist，启动退出 1，未启动 APK。保持资源内容不变，将相同文件放入隔离程序根的 web/dist 后通过身份校验。测试 TLS 和 DNS 仅用于本机隔离连接，配对 WebSocket 升级返回 101。未更换日常版。
- [桌面退出记录](desktop-exit.txt)和[进程、构建与端口核对](cleanup.json)覆盖首次失败及修复后运行。两个桌面壳分别退出 0。Android 采集进程退出 0，模拟器、核心及临时代理已退出，所用监听已释放。保留原有 Edge、ADB 服务和用户其他程序。

本次只验收群正文及其对应的 CLI 操作结果。设备为模拟器，未覆盖物理手机、正式包远程导航或其他历史实验的整段界面。
