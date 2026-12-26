# 配对恢复与同群读回 · 2026-12-17

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> **2026-12-17 复审更正。** 保留在线读回和邀请证据。短断重新签发、扫码取消、换机及失效分类待补（M1、M2、F2）。见[统一修复与验收](../2026-12-19-resolve-archive-review-findings/acceptance.md)。以下为原始记录。

## 同一数据根，两个前台

本轮开始前已核对实例。两端串行使用 %TEMP%/aliasagent-uxcreation/aliasagent-test-work，先 Windows 后 Android。截图分别来自可见窗口只读采集和模拟器屏幕只读采集，无输入脚本。测试后均已停机，未启动日常版。

- Windows [构建和端口](evidence/paired-build.json) · [CLI 写入及核对](evidence/review.json) · [显示请求](evidence/desktop-show.jsonl) · [成员](evidence/pc-added.png) · [入口关闭，仍有设备记录](evidence/pc-panel.png) · [本地状态](evidence/mobile.json) · [退出和告警](evidence/paired-cleanup.json)
- Android [构建及清理](evidence/android-build.json) · [前台、端口、显示请求、名单与截图哈希](evidence/groups.jsonl) · [两人群](evidence/android-added.png) · [当前电脑](evidence/android-access.png) · [27 条状态采样](evidence/mobile-checks.jsonl)

Windows 通过 group.create 创建「移动连接验收」，group.member.add 仅写一次。两端 group.list 读回群 e98f1ba1-cdd0-4bde-802d-b1052921b53d，群主 41557fc2-5e06-408c-b7b2-032abfbe8084，连接检查员 e075f881-ad89-4dc6-9e44-28ea128b89b8。两端截图显示两人，具体 ID 来自 CLI。没有在手机上模拟点击加人。

## 逐项对照

- M01、M02、M12 有本轮两端面板及[真实临时隧道开关记录](../2026-12-19-stabilize-mobile-tunnel-recovery/verification.md)，两端实际入口环境不同。M03–06 的折叠、差异、断连确认、取消及读回由组件验证。没有预留域名和第二台获授权电脑。CLI 不能展开面板或代替外部浏览器返回，配置重开后的画面待验。
- M07–09 在已授权 Android 模拟器前台、隔离 TLS 入口运行 mobile pair、mobile status 和再次 pair。到期 1797446069152，185 毫秒后读回空值，再次生成到期 1797446189372。全程同一代、1 台设备、收到 1 至 9 次心跳。CLI 邀请不回灌界面，实际码图和打开链接仅有组件证据，未保存邀请。M10–11 由 Rust 隔离协议验证撤销、续期、跨地址拒绝和使用即失效。没有另一台可撤销的测试设备，保留唯一配对。历史撤销画面不计入本轮。
- N01–08、L07、L11 中，本轮验证原有授权冷启动、同址续期、原会话、换机入口与无重复原生栏。原生地址判断及取消由 8 项 Android 单测覆盖，聊天草稿、返回和控制状态由 Web 组件覆盖。系统相机授权、扫码、切换第二入口、切后台断网与恢复、断开瞬间的手机发送次数、真实换址及撤销后重扫缺少 CLI 入口或外部条件，保持待验。键盘与历史证据见[上轮记录](../2026-12-17-simplify-session-and-template-creation/verification.md#键盘与换机)，[逐项清单](../2026-12-19-add-android-mobile-client/gui-parity.md)保留原结论。
- MobileAccess 18 项通过。补入超时后针对变更路径复核 8 项，并新增 1 项。读取满 8 秒时取消旧请求，同一时刻可以开始下一次状态轮询，仅有一个活动读取，无写操作。Rust device_survives_restart_but_grants_do_not 验证使用后到期字段清空。测试输出在临时目录 aliasux-pair-final、aliasux-timeout 和 aliasux-timeout-2，构建与协议记录在 build/ux-recovery-1217。

任务 3.3、3.4 的完成范围是对照清单、执行可达操作和登记缺口。其余 GUI 分支继续在 Android 清单跟踪。
