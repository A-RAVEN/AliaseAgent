# Android 2.4 既有操作交叉核对

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

逐项比对 Android 栏、实际操作记载和对应原图，并向手机操作者核对自动选择与成员页返回。以下只复用当时的动作及其结果。[现行矩阵](../acceptance.md) · [Android 操作记录](android-interactive.md)

| 编号 | 已实做且可核对 | 仍缺或应分开记录 |
| --- | --- | --- |
| G24 / G34 | 手机操作者确认 G34 初次发送一直使用「自动选择」，正文请群主派工。Android 原消息下可见具名复核成员读取一次并交付、值班成员暂停；重试后的同轮公开时间线及反应链显示复核、值班各一位完成。G34 对照按用户序号 9 将断线前后绑定到同一回执。这足以复用 G24 的自动发送、公开时间线和链结果。[原轮及暂停](android-g34-first-read-and-paused.png) · [同轮重开终态](android-g34-reopened-read-once.png) · [同序号与工具次数](android-group-recovery-readback.md) | 没有单独打开路由详情界面的证据。若「核对路由」要求读取独立路由记录，把该检查点保留待验。G34 已在矩阵，不必重跑。 |
| S19 / T05 | 同一带图草稿在模板撤回图片模态后显示「只能接收文字」，保留原缩略图并显示恢复选项；重新勾选图片、保存并返回后，原图仍在且发送按钮恢复。真实发送显示一图和完成回复。可在 S19 复用警示和恢复，T05 已记录。[仅文字警告](android-template-modality-withdrawn-chat.png) · [恢复原草稿](android-template-modality-enabled-chat.png) · [实发带图](android-template-avatar-in-new-chat.png) | 界面显示「按文字发送」，这次手机未按该按钮。另一会话实际移除并重选图片，属于 S18 与换模板路径。[移除后](android-single-attachment-removed.png) · [历史带图](android-single-image-history-reopened.png) |
| L03 / L08 | Android 独立列表的全屏形态可见。实操记录还明确从带图单聊返回列表，重开同一会话后读回历史附件；两条草稿往返也可辅证选中另一会话再返回。[独立列表](android-provider-return.png) · [重开原会话的图片历史](android-single-image-history-reopened.png) · [草稿 A](android-draft-a-restored.png) · [草稿 B](android-draft-b-restored.png) | 现行 L08 的 `android-layout-list-selected.png` 实图仍是会话正文，鼠标位于左上「返回」附近，不能说明列表已经显示原项高亮。`android-provider-return.png` 证明独立列表和一个选中条目，但属于另一操作。原列表读回不足以核对某条回退动作后的行高亮。[现有 L08 原图](android-layout-list-selected.png) |
| L04 | 手机操作者确认，在同一长历史群「验收长群聊 · 甲与乙」打开成员全页，从该页点产品的「返回」回到原群，再重开同一成员并继续加载较早记录。原图核对成员甲/乙全页与重开后甲仍从 083 显示。[公开群页](android-group-public-anchor-after.png) · [成员甲](android-group-private-member-a.png) · [成员乙](android-group-private-member-b.png) · [重开成员甲](android-group-member-history-return.png) | 「点返回→群页」这个动作由同次操作者记载确认，没有单独保存按下后第一帧。L04 手机只验窄屏进退，无须重做桌面的拖宽。 |
| G02 | 手机真实创建空群，随后添加成员、编辑并保存群公告，群详情能读到新文本。另一个 G21 故障流程验证旧公告编辑后，重开同一公告表单可读到保存值。可复用新群详情和公告读回检查点。[先创建空群](android-group-empty-created.png) · [群详情公告](android-group-announcement-saved.png) · [G21 重开公告](android-group-notice-retry-reopened.png) | 手机操作者确认未在「配置新建」时先填公告再点创建。这个提交入口仍待验。 |
| G31 | Android 已打开普通网关成员的公开发言、私有过程和真实上下文；也分别保存过 Codex 模板，以及在 Codex 首启单聊实际获得受控 App Server 回复。[普通群成员的真实上下文](android-group-reviewer-runtime-context.png) · [手填 Codex 模板](android-codex-template-reopened.png) · [Codex 单聊回复](android-wizard-local-codex-reply.png) | 手机操作者确认尚未在群内添加 Codex 成员并查看其原生 thread 说明及同一成员的公开/私有活动。现有两类截图各来自不同流程，不能记录为 G31 通过。 |
| R10 | 在 Android 模板中选场景、固定角色卡 `qarol · v1`，派生时实际读到保留该绑定。图中有「移除角色卡」和固定版本，操作记录写明先设置工具和固定角色再派生。[场景角色版本](android-derivation-scene-role.png) · [派生模板里的固定角色](android-template-derived-pin.png) | 未见手机在同一模板再绑定共享片段、查看指定版本正文，并保存重开后对照两类绑定。群成员加入时预览共享片段不能代替模板保存。[成员加入前组合](android-member-role-and-fragment-preview.png) |
| M01 | 手机移动访问面板显示「公网入口已就绪」、隔离 HTTPS 地址及设备列表，实操记录还确认撤销辅助设备后当前手机仍可返回会话列表。[移动访问面板](android-revoke-ipad-result.png) · [撤销及返回记载](android-interactive.md) | 没有保存该次关闭面板后即时显示的列表画面。无需用其他设备实际开启隧道的记录替代当前地址和设备状态。 |
| L11 | 手机已实际从 Android 最近任务恢复同一图文草稿；另一次断开回包后重连，读到原正文和唯一交付。两项各自有真实操作记录。[最近任务恢复草稿](android-layout-recents-restored.png) · [重连后唯一交付](android-send-reply-lost-one-delivery.png) | 尚未核对同一轮发送期间实际切到系统后台、发生短暂无网，再切回以核对连接与唯一交付。 |
| S17 | Android 实际打开键盘输入草稿，返回收起后仍保留，从重开的键盘及发送区发出同一单行图文并收到交付。[键盘和草稿](android-layout-keyboard-composer.png) · [收起后草稿](android-layout-keyboard-back.png) · [真实交付](android-template-avatar-in-new-chat.png) | 未见多行正文、输入法确认候选及最终送出次数的同一轮记录。现有输入/提交只能作部分覆盖。 |

G10/G11/G13 的成员编辑原图显示模板、工具子集和思考强度控件，但这次保存的实际改动是提示词追加。S03 的故障前原图显示「预览提示词」入口，但没有在创建前展开整份组合及缺能力反馈。上述界面存在性不计入相应验收动作。[成员编辑重开](android-group-member-edit-reopened.png) · [配置新建故障前](android-session-create-config-before-fault.png)
