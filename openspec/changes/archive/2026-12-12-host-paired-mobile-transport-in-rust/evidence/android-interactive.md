# Android 模拟器交互验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

使用独立 Android 35 AVD、验收 APK、本机 Rust 候选和本地 TLS 夹具。Android Emulator 37.3.10 的 `imagefile` 后置相机以 Windows 桌面实际签发二维码的截图为素材。将截图转换为真正的 PNG 并重新打开 APK 的扫码控件即可加载素材。配对由 APK 的摄像头识别和交换流程完成。证据只保留结果页和会话，不包含二维码或邀请值。

| 操作 | Android 实际结果 | 截图 |
| --- | --- | --- |
| 扫描过期二维码 | APK 提示「需要重新配对」 | [拒绝结果](android-expired-rejected.png) |
| 扫描新签发二维码 | 进入配对后的会话列表 | [会话列表](android-paired-sessions.png) |
| 打开现有生成图并点开大图 | 显示完整 AliasAgent 图标 | [聊天中的图片](android-existing-image.png) · [大图预览](android-existing-image-preview.png) |
| 打开「移动传输验收群」 | 加载原群历史，显示已移除临时验收员原有交付 | [群历史](android-group-history.png) |
| 打开群设置及「请谁回复」 | 群主为值班群主，现有成员为值班成员、值班群主、记录员和复核成员 | [群主](android-group-owner.png) · [成员](android-group-members.png) |
| 新建单聊，点击发送 `Android QA single 5558` | 发送完成，显示夹具回复 | [Android 单聊](android-single-sent.png) |
| 选择值班成员，点击发送 `Android QA named group 5558` | 值班成员回复「夹具交付成功」，群主跳过 | [Android 点名交付](android-group-named-sent.png) |
| PC 回发到同一单聊和同一群 | Android 读到两条 PC 原文和两次交付，群内显示复核成员的具名回复 | [单聊读回](android-single-desktop-readback.png) · [群读回](android-group-desktop-readback.png) |
| 在移动访问面板撤销辅助 iPad | iPad 从设备列表消失，辅助连接收到 4003，当前 Android 仍能返回会话列表 | [Android 撤销结果](android-revoke-ipad-result.png) · [辅助设备连接记录](mobile-revocation-observed.json) |
| 从设置打开 Provider，修改既有验收 Codex Provider 关闭超时并重新打开 | `qa-local-harness` 关闭超时由 1500 改为 1600 ms，Android 和 PC 都读到 1600。夹具故意配置不存在的 Codex 程序，自动探测失败符合预期 | [打开列表](android-provider-list.png) · [重开表单](android-provider-timeout-reopened.png) · [返回会话列表](android-provider-return.png) |
| 在两个会话分别写入草稿并往返 | 两个会话各自恢复 A、B 两条不同草稿，均未发送 | [草稿 A](android-draft-a-restored.png) · [草稿 B](android-draft-b-restored.png) |
| 点击图片、取消系统选图，然后从 Downloads 选择夹具 | 取消后草稿 B 保留；重新打开 Android 系统选图，选取图片后在原会话显示待发送预览和同一草稿 | [系统选图](android-picker-open.png) · [取消读回](android-picker-cancel-draft.png) · [下载目录](android-picker-downloads.png) · [待发送预览](android-picker-attachment-preview.png) |
| 更换个人头像并从桌面恢复默认 | Android 通过系统选图上传；桌面重新打开后读到自定义头像并恢复默认；Android 重启应用，沿用已保存的配对并读回默认图案 | [Android 上传后](android-profile-avatar-uploaded.png) · [Android 默认头像](android-profile-avatar-restored.png) |
| 读取桌面配置的模板并往返验证头像 | Android 在 `pc-qa-modality` 编辑器读到 medium、文字模态、压缩阈值 30 和等待阈值 78；选取并保存自定义头像后在模板列表读到蓝色图标；桌面清除后 Android 重新打开列表读到默认橙色图案 | [桌面配置读回](android-template-desktop-readback.png) · [模板上传后](android-template-avatar-uploaded.png) · [模板清除后](android-template-avatar-cleared.png) |
| 进入场景素材库并返回 | Android 系统返回键和页面内「关闭」均回到模板列表 | [打开素材库](android-scene-library-open.png) · [系统返回](android-scene-system-back.png) · [页面关闭](android-scene-close-to-template.png) |
| 创建场景并切换共享库 | 创建 `Android QA scene 5558`，切至共享库看到桌面发布的「交付检查」v1，再切回新场景 | [共享库](android-scene-shared-library.png) · [新场景](android-scene-created-reopened.png) |
| 新建角色卡并发布到共享库 | 在测试场景创建 `Android QA Role 5558` v1；发布后切至共享库并打开，读回同一正文 | [角色卡 v1](android-scene-role-v1.png) · [共享库打开](android-scene-role-published.png) |
| 检索共享素材 | 输入无匹配关键字后列表显示「没有匹配素材」；改回角色名称后列表恢复该角色卡 | [无匹配](android-scene-search-empty.png) · [恢复命中](android-scene-search-restored.png) |
| 新建空群并添加首位成员 | 空群提示先添加成员并禁用发送；加入 `Android QA Owner 5558` 后指定其为群主，成员列表显示群主标记 | [空群](android-group-empty-created.png) · [指定群主](android-group-new-owner.png) · [成员列表](android-group-member-owner-badge.png) |
| 配置并编辑复核成员 | Android 在加入前预览角色卡、共享片段和专属说明；加入后修改实例追加说明，保存重开读回 `Android QA instance edited 5558` | [加入前预览](android-member-role-and-fragment-preview.png) · [加入后成员](android-group-reviewer-joined.png) · [编辑重开](android-group-member-edit-reopened.png) |
| 编辑新群公告并检查实际上下文 | 保存群公告 `Android QA announcement 5558`；清空保存并重开编辑读到空白；恢复后点名复核成员，Android 在该次交付打开真实上下文，桌面从同次上下文读到最新公告 | [公告](android-group-announcement-saved.png) · [清空](android-group-announcement-cleared.png) · [成员交付](android-group-announcement-context-delivered.png) · [真实上下文](android-group-reviewer-runtime-context.png) |
| 清除和恢复群主 | Android 选择「未指定」后可再选回 `Android QA Owner 5558` | [未指定](android-group-owner-cleared.png) · [恢复](android-group-owner-restored.png) |
| 更改群反应开关和轮数 | Android 关闭自发反应及并行反应，设置轮数为 7，关闭并重开群设置后读回两个关闭状态及轮数 | [重开群设置](android-group-reaction-settings-reopened.png) |
| 选择群工作目录 | Android 通过群的 PC 工作目录选择器选中夹具 `workspace`，保存后再打开选择器定位到同一目录；截图遮去本机路径的识别部分 | [已选目录](android-group-workspace-selected.png) · [重开目录](android-group-workspace-picker-reopened.png) |
| 移除待发送图片、重新选图并发出 | 从待发区移除图片，切到支持图片的 `pc-qa-worker` 并重新选取相同测试图，发送 `Android QA image 5558`，收到「夹具交付成功」。返回列表重开仍可展示历史附件 | [移除后](android-single-attachment-removed.png) · [交付](android-single-image-sent.png) · [历史附件](android-single-image-history-reopened.png) |
| 从未配置核心的首启向导选择本地 Codex | Android 扫描对应核心签发的二维码、在首启选择「使用本地 Codex」、创建默认 `general` 单聊并实际收到受控 App Server 的回复 | [向导初始](android-wizard-local-entry.png) · [启动完成](android-wizard-local-complete.png) · [单聊交付](android-wizard-local-codex-reply.png) |
| 从未配置核心的首启向导连接 HTTP Provider | 合成错误凭据得到 HTTP 401，表单保留；修正后返回 `QA Chat Vision` 模型。返回上一步并将连接根更改为 `/alternate`，成功重新探测；勾选图片模态并启动，从默认 `general` 会话实际发送并收到夹具交付 | [HTTP 401](android-wizard-http-401.png) · [模型目录](android-wizard-http-probed.png) · [返回表单](android-wizard-http-back-retained.png) · [替代根](android-wizard-http-alternate.png) · [图片模态](android-wizard-http-vision-checked.png) · [真实交付](android-wizard-http-chat-reply.png) |
| 发送明确拒绝后重试带图原消息 | 隔离核心返回「实例正忙」，Android 通过「重试原消息」交付原文及原图，历史中仅一条消息及一次回复 | [明确拒绝](android-send-busy-before-retry.png) · [单一交付](android-send-busy-retry-one-image.png) |
| 回包前断连并重读交付 | 夹具执行原消息后丢弃回包，Android 重连后读到一条原消息和一次回复 | [重连后的单一交付](android-send-reply-lost-one-delivery.png) |
| 抵达核心前断连并查询待确认发送 | 原图文显示「送达待确认」，重连查询仍待确认；再次查询后下一条独立图文草稿保留 | [断连](android-send-before-disconnect.png) · [重连查询](android-send-before-queried.png) · [保留下一图文草稿](android-send-before-next-draft.png) |
| 清空实例追加说明，核对创建快照与实际请求 | 在最终 G12 夹具从 Android 读到桌面编辑的 `QA_G12_APPEND_NEW`，清空并保存，重新打开仍为空；点名发送并获得交付。Android 的创建快照仍保留 `QA_G12_APPEND_OLD`；PC 在同一轮实际 system 读到旧、新追加均为零次，角色、片段、公告、专属说明均为一次 | [读回 NEW](android-g12-append-new-readback.png) · [清空重开](android-g12-append-cleared-reopened.png) · [实际交付](android-g12-after-clear-delivered.png) · [创建快照](android-g12-original-snapshot-old.png) |
| 缺失工具时更换模板或编辑原模板 | 从会话警告进入换模板，选择 `general` 后发送成功；在独立会话从警告进入模板管理，编辑原模板，移除陈旧工具，选取 `read_file`，保存返回原会话后实际交付。缺少 `description` 的技能以警告显示，不阻断交付 | [缺工具警告](android-missing-tool-switch-warning.png) · [换模板并交付](android-missing-tool-switched-delivered.png) · [编辑工具](android-missing-tool-edited-read-file.png) · [原模板交付](android-missing-tool-repaired-delivered.png) |
| 读取缺少占用拆分的上下文 | Android 实际发送后查看上下文。合计为未知，无占用环，本轮输入为 30、输出为 15 | [真实用量视图](android-usage-legacy-unknown.png) |
| 预览损坏 HTML 并恢复同一预览 | 实际生成引用，打开后显示仅支持 UTF-8 和重试按钮。夹具恢复同一文件后，Android 点原预览的重试按钮加载报告，一月 12 条；点击二月后显示 18 条 | [损坏错误](android-html-damaged-preview.png) · [重试恢复](android-html-retry-recovered.png) · [二月交互](android-html-restored-february.png) |
| 展开小编辑与大编辑的真实差异 | 小编辑展示第 1 行文本和第 2 行数字的逐行增删。大编辑期间曾重连，恢复后读回唯一交付，详情说明差异过大而省略展示，原始结果仍显示 24000 次替换 | [逐行差异](android-diff-small-lines.png) · [执行时重连](android-diff-large-reconnecting.png) · [超限省略](android-diff-large-omitted.png) · [原始结果](android-diff-large-raw-result.png) |
| 模型 503 后重新发送 | 首轮出现真实 HTTP 503 与失败消息，重新输入同一标记发起新一轮后成功 | [失败](android-single-model-503.png) · [重新提交](android-single-model-503-resubmitted.png) |
| 停止正在生成的单聊 | 发出延迟消息后点「停止」，界面显示「已取消」和可继续发送；下一轮实际交付 | [运行](android-single-delay-running.png) · [取消](android-single-stop-terminal.png) · [第二轮成功](android-single-after-stop-delivered.png) |
| 翻阅长单聊并回到底部 | 初始显示第 160 条，往上翻至第 122 条，点回到底部后恢复第 160 条 | [初始尾部](android-single-long-history-tail.png) · [较早历史](android-single-long-history-scrolled.png) · [回到底部](android-single-long-history-bottom.png) |
| 加载群公开历史并核对滚动锚点 | 点击「加载更早消息」后，旧首条 095 保持在原位，上方增加 094；继续上翻看到 089 | [加载前](android-group-public-anchor-before.png) · [加载后](android-group-public-anchor-after.png) · [较早历史](android-group-public-history-earlier.png) |
| 切换成员私有记录与分页 | 甲乙各自展示其公开发言和私有标记；成员详情底部加载更早记录后从 089 扩展至 083，切乙再切回甲仍显示 083 | [历史甲](android-group-private-member-a.png) · [历史乙](android-group-private-member-b.png) · [较早记录](android-group-member-earlier-083.png) · [切回甲](android-group-member-history-return.png) |
| 从同一消息读取 Markdown 和带行号的源码 | 源码预览定位并高亮第 80 行，向上滚动到第 46 行，关闭后在同一消息打开 Markdown 摘要 | [位置高亮](android-file-preview-source-line80.png) · [滚动](android-file-preview-source-scrolled.png) · [Markdown](android-file-preview-markdown.png) |
| 复制已解析的完整路径和不可解析的原相对路径 | 分别从两个预览复制，关闭后粘贴进未发送草稿。解析成功的路径以 `qa-preview-note.md` 结尾，证据遮住本机前缀；失败引用仅复制 `qa-preview-pending.txt`，与引用元数据逐字匹配 | [粘贴绝对路径](android-reference-fullpath-pasted.png) · [原引用](android-reference-raw-path.png) · [粘贴相对路径](android-reference-raw-path-pasted.png) |
| 重试原文件预览 | 缺失文件在原预览重试仍报错；夹具原位恢复后再点同一重试，读到「隔离预览故障已恢复」 | [缺失并重试](android-file-preview-missing-retried.png) · [恢复](android-file-preview-restored.png) |
| 重试缺失的消息图片 | 第一次打开与重试都报「图片不存在或不属于当前视图」；夹具恢复原图后，通过原重试按钮再次显示缩略图，可点开全尺寸预览，关闭后返回会话 | [首次错误](android-missing-attachment-error.png) · [首次重试](android-missing-attachment-retried.png) · [恢复缩略图](android-missing-attachment-restored.png) · [完整图](android-missing-attachment-fullsize.png) |
| 查看持续刷新的浏览器工具视口 | 实际触发 `browser_navigate`，从工具卡点「看页面」打开本机隔离测试页，地址为 loopback，页面计数从 52 变为 66；关闭后返回原消息 | [第一次截图](android-browser-viewport-live-a.png) · [持续刷新](android-browser-viewport-live-b.png) |
| 重启后读取浏览器历史工具卡 | 核心从同一数据根正常重启后自动重连，在原历史卡点「看页面」，显示 `browser.screenshot` 的 `unknown_context`，关闭浮窗后回到原消息 | [失效上下文](android-browser-history-unknown-context.png) · [退出预览](android-browser-history-error-closed.png) |
| 展开并收起思考和真实工具过程 | Android 实际发送后见思考过程，完成时点开思考正文及唯一一次 `read_file`，核对文件参数和返回正文，再收起两处 | [思考展开](android-tool-thought-expanded.png) · [工具参数及结果](android-tool-read-details.png) · [收起](android-tool-thought-and-execution-collapsed.png) |
| 创建会话失败后保留配置并重试 | 配置新会话实际点「创建」后遇到一次指定 S05 故障，专属说明草稿和所选模板仍在。原表单再次创建成功，打开已保存提示词恢复专属说明 | [提交前](android-session-create-config-before-fault.png) · [失败留稿](android-session-create-failed-draft.png) · [成功后快照](android-session-create-recovered-snapshot.png) |
| 停止请求失败后恢复发送 | 延迟模型运行中实际点停止，收到一次 S24 错误并显示重试停止入口。原模型自然完成后，输入一条独立消息并成功交付 | [错误与入口](android-stop-rejected.png) · [原轮完成](android-stop-recovered.png) · [另轮成功](android-stop-recovered-subsequent.png) |
| 真实上下文读失败后重试 | 点击读取完整上下文遇到一次 S28 错误，从同一位置重试加载真实 JSON，读到本轮用户正文及专属说明 | [失败](android-context-detail-fault.png) · [重试结果](android-context-detail-retry.png) |
| 公告写入失败后保留草稿 | 旧公告在群页可见，第一次保存遇到一次 G21 错误，新公告草稿仍留在弹窗；直接重试并重开，读到新正文 | [旧公告](android-group-notice-before-fault.png) · [失败留稿](android-group-notice-failed-draft.png) · [保存后重开](android-group-notice-retry-reopened.png) |
| 成员快照读失败后重试 | 重新进入群让首位成员预取失败，第二位成员仍正常显示空态；切回首位并点击重试，恢复「本次运行内没发过言」 | [首位失败](android-member-snapshot-fault.png) · [第二位正常](android-member-snapshot-other-healthy.png) · [首位恢复](android-member-snapshot-recovered.png) |
| 头像上传在连接中断后恢复 | 通过系统 Files 选择合成无效图片，返回时界面报告「上传头像失败：WebSocket 未连接」；重新选择有效测试图后成功，再从 Android 恢复默认。未观察到图片格式校验错误 | [选择的文件](android-avatar-invalid-file-picker.png) · [连接错误](android-avatar-upload-disconnected.png) · [上传恢复](android-avatar-upload-recovered.png) · [手机恢复默认](android-avatar-reset-from-mobile.png) |
| 重试断线前已暂停的成员步骤 | Android 单次发送后复核成员读取并交付，值班成员暂停。实际停止 TLS 转发时按钮置灰，恢复后点击原「重试此步骤」一次。曾短暂显示「无法同步链状态，请稍后查看」，随后自动显示交付，无需再次点击。手机重开群仍只有一次读取，两名成员各交付一次；PC 核对仍为原序号 9 及唯一回执 | [初次暂停](android-g34-first-read-and-paused.png) · [断线](android-g34-offline-paused.png) · [重连](android-g34-reconnected-paused.png) · [重开后的结果](android-g34-reopened-read-once.png) |
| 结束断线前已暂停的成员步骤 | Android 单次发送、离线及重连后，重进群并从原暂停卡点击结束。重开后显示「本次纠正已结束」且控制按钮消失；复核成员一次读取及一次交付，值班成员没有交付；PC 核对仍为原序号 13 及唯一回执 | [初次暂停](android-g35-first-read-and-paused.png) · [断线](android-g35-offline-paused.png) · [重连](android-g35-reconnected-paused.png) · [重开的已结束状态](android-g35-reopened-read-once.png) |
| 首启错误地址与应用重新打开 | 错误环回路径返回 404、表单保持；编辑时出现 Android 应用无响应，关闭应用后配对仍在，未提交的向导草稿清空。重填正确地址和合成凭据后读到 QA Chat Vision 并完成向导 | [404](android-wizard-wrong-address-404.png) · [ANR](android-wizard-android-unresponsive.png) · [重开](android-wizard-reopened-after-anr.png) · [目录](android-wizard-address-recovered-model.png) |
| 保存自动发现的 Codex Provider 与手填模板 | 在专用 Codex 夹具保存留空命令及 7000 / 1700 ms，重开确认。创建模板使用该 Provider，目录未可用时手填 qa-codex-manual 和 medium，保存重开均保留 | [Provider](android-codex-auto-provider-reopened.png) · [模板](android-codex-template-reopened.png) |
| HTTP Provider 引用迁移及全局生图配置 | 手机保存新名后重开原模板见同一模型及新 Provider。全局生图先选目录，改为手填，清除并重开见未设置 | [迁移](android-provider-reference-migrated.png) · [目录](android-global-image-catalog-reopened.png) · [手填](android-global-image-manual-saved.png) · [清除](android-global-image-clear-reopened.png) |
| 模板派生、删除与清空工具 | 筛选批量取消两项保留未匹配工具，清空后重开仍为 0。另设 read_file 和固定角色 v1，派生保留正文、工具和角色；原模板有两条会话引用不得删除，无引用派生可删除 | [未匹配工具](android-tool-hidden-remained.png) · [零工具](android-tool-empty-reopened.png) · [派生角色](android-template-derived-pin.png) · [派生工具](android-template-derived-tool.png) · [删除受限](android-template-referenced-delete-rejected.png) · [派生删除](android-template-disposable-deleted.png) |
| 同轮流式和两种命令终态 | 真 SSE 从首段逐步增长到第 16 段；Android 展开真实运行命令的结果，分别读到退出 0 和 QA_CMD_OK、退出 7 和 QA_CMD_FAIL | [流式首段](android-stream-first.png) · [末段](android-stream-final.png) · [命令运行](android-command-running.png) · [退出 0](android-command-success.png) · [退出 7](android-command-fail.png) |

终端为 Windows 上的 Android 模拟器，网络使用隔离 DNS、限定 CONNECT 和 HTTPS 夹具。[严格 TLS 健康请求证据](android-loopback-health.json)
