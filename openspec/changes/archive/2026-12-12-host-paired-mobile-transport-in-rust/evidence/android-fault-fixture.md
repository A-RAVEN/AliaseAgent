# Android 一次性故障恢复

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

5558 使用独立配对入口 19447。故障开关只拒绝一次 Android 端对应的 RPC，其余操作与重试由真实核心处理。布防、消费及桌面读回按项记录。扫码经专用私码页签发，截图不含活码。

该常驻夹具 worker 为 `paired-mobile-final-fixture.dill`，SHA-256 为 `E89D1AA639088961D895A2C1A1143F4923351FF9AD5283728DDA95A323AFA618`。这些交互检查使用关停修复前已在线的产物。

| 项目 | Android 鼠标与恢复 | 独立桌面读回 |
| --- | --- | --- |
| S05 创建会话 | [创建前已经填写配置](android-session-create-config-before-fault.png)，传输层实际拒绝创建后[原表单和草稿保留](android-session-create-failed-draft.png)。从原表单重试，打开[新会话的原提示词快照](android-session-create-recovered-snapshot.png)。代理确认仅拒绝一次。 | [真实桌面页面读回原提示词快照](desktop-android-session-create-retry-snapshot.png)。本机协议也确认只有一个新会话带有该快照。 |
| S24 停止失败 | 使用已存在的延迟模板，在真实生成时点击停止，[看到隔离错误和「重试停止」](android-stop-rejected.png)。原轮随后[自然完成](android-stop-recovered.png)，继续发送并[读到新回复](android-stop-recovered-subsequent.png)。覆盖恢复发送分支。 | 本机协议读到原轮一次交付及后续独立的一条用户消息与一次交付。 |
| S28 真实上下文 | [读取实际上下文失败](android-context-detail-fault.png)后点击原位重试，[显示完整原始上下文](android-context-detail-retry.png)。代理确认仅拒绝一次。 | 本项的失败及原位恢复证据来自 Android 实际页面。 |
| G21 群公告保存 | 从[原公告](android-group-notice-before-fault.png)进入编辑，第一次保存被拒绝，[新草稿仍留在弹窗](android-group-notice-failed-draft.png)，同弹窗保存并重新打开[读回新公告](android-group-notice-retry-reopened.png)。代理确认仅拒绝一次。 | [真实桌面群公告同步显示新正文](desktop-android-notice-retry-readback.png)。本机 `group.list` 也只有一组读到相同新公告。 |
| G32 成员快照读取 | 离开并重新进入群，触发首屏读取。成员视图显示[目标成员读取失败](android-member-snapshot-fault.png)，[另一成员仍显示正常结果](android-member-snapshot-other-healthy.png)。回到目标点重试，[读取为本次运行中尚无发言](android-member-snapshot-recovered.png)。代理确认仅拒绝一次。 | 本机协议对同组目标成员返回有效的空快照。 |
| A03 头像上传故障 | 真实选择器选中[合成坏图片](android-avatar-invalid-file-picker.png)，返回后界面实际报告[上传头像失败，WebSocket 未连接](android-avatar-upload-disconnected.png)。重新选择有效图后，[新头像显示且错误消失](android-avatar-upload-recovered.png)，随后恢复默认。覆盖暂时连接故障与重试。 | 恢复后通过本机配置 RPC 读到测试头像指向该隔离根内具有真实 PNG 标头的文件。 |

桌面本机协议读回作为单独的跨端数据确认记录。

现存 19447 常驻进程早于 `A03` 加入故障列表，控制台拒绝 A03 布防。本次改走 Android 真实选图路径，界面只报告连接错误，未验证产品的图片格式校验或头像资料读取失败。
