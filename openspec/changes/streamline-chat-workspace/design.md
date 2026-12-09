## Context

Windows 原生壳和 Android WebView 共用聊天组件。现状依据来自[双端验收矩阵](../add-android-mobile-client/gui-parity.md)，下列截图用于定位改动前的行为；新设计仍待实施和现场验收。

| 基线 | 可复核的现象 |
| --- | --- |
| L02、L10、S06、S17 | Windows 在极窄窗仍保留 Hi 群，回复对象被截短。Android 修复后键盘上方可发送短草稿，但提示词占据一段高度。矩阵把长草稿列为待验。[Windows 窄窗](../add-android-mobile-client/evidence/mouse/win-narrow-selected.png) · [Android 键盘](../add-android-mobile-client/evidence/mouse/android-keyboard-prompt-fixed.png) |
| G14、G24、G25、G27、G29 | Windows 群页并列设置、发言人及成员编辑；Android 已能点名 A、分别查看成员。部分失败恢复仍需夹具。[Windows 宽屏](../add-android-mobile-client/evidence/mouse/win-wide-selected.png) · [Android 点名 A](../add-android-mobile-client/evidence/mouse/android-second-speaker-result.png) |
| N09、S18、S19、S20 | Android 带图消息下方有“本次只发送了文字”。S19 的换模板重试和 S20 重复消息核对仍待验。[Android 发送后提示](../add-android-mobile-client/evidence/mouse/android-image-preview-return.png) |
| G22、G23 | 群目录保存后列表只露出公共路径前段；Windows 同步读回已验，本机保存尚待验。[Android 群目录](../add-android-mobile-client/evidence/mouse/android-group-folder-saved.png) · [Windows 读回](../add-android-mobile-client/evidence/mouse/win-synced-group.png) |

## Goals / Non-Goals

从会话打开到查看回复，让用户在当前视图找到输入、回复对象、发送结果以及失败后的可用操作。移动连接状态只占紧凑入口，点入后的设备信息和“换电脑”由 `mobile-connection-guidance` 负责。群协议纠正次数和恢复语义由 `bound-group-protocol-corrections` 定义。

## Decisions

1. **编辑区和阅读区分别滚动。** 在现有 ChatShell、ChatScreen、Composer 和 GroupView 上调整层级。PC 输入区可展开填写多行并收起，留出上一条消息；Android 用可见视口安排键盘上方的控件，提示词按需进入详情再返回。对同一会话保存编辑草稿、附件、回复对象和滚动锚点。保持 PC 左侧栏、可调分隔线和“群聊 / 成员视图”标签，手机沿用列表、群详情、成员页和逐层返回。
2. **选择器直接说明选的是回复者。** 自动选项根据当前反应开关与群主路由解释可能结果，允许无人回应；实名选择复用 speaker，正文 @ 仍交给核心。群主、反应与轮数在群设置中编辑，自发和并行开关同排，链中遵守原禁用规则。成员状态摘要按成员 id 对应原轮次，暂停行只呈现核心公开给操作者的信息及可用操作。
3. **提交意图与执行终态分别处理。** SendTracker 在首次点击时同步锁定该次提交，用 clientSendId 核对回执，从 userSeq 关联持久历史。锁按操作，不锁整个忙碌群。已受理但执行失败只提供明确支持的恢复或查看详情；确认未受理才允许原标识重试。新草稿单独保存。网络响应丢失期间的 UI 只查询。对已移除成员保留历史标记并从可点名名单剔除。
4. **图片提示放在待发缩略图旁。** Composer 使用已成功选定的模板与有效输入模态，未声明按已有 text 默认。尚未取得模板和已取得但未声明图片是两种状态。允许改模板再发、移图，或明确按原降级规则发送；核心端仍按实际模板能力校验。兼容旧记录上的降级提示和附件预览。
5. **群目录摘要保留有区分度的末段。** 标签显示“PC 上的群工作目录”，短路径完整，长路径把根与末段分开排版，中间可省略。盘符、UNC 共享根和默认目录有独立显示。点击、触摸或键盘展开只读完整路径，“切换”仍打开现有目录选择器。展示格式不参与保存。

## Risks / Trade-offs

- 现有 `agent-group-chat` 把可见文字固定为“发言人”，`web-chat-screen` 也引用此文案。两项完整 MODIFIED delta 同步更新，同时保留单聊模板下拉的尺寸与位置。群目录原要求用悬停读取截断值，完整 delta 增加触摸、键盘和末段可辨。
- `mobile-web-chat` 已有回执去重、阅读锚点、草稿和键盘义务；`chat-panel-layout` 保留了可调侧栏；`image-input` 明确了文字替代块。本改动沿用这些契约。回执未知不等于模型失败。旧核心缺少恢复动作时可查看原因。
- 用户可能连续主动输入两条相同文字；按提交标识与草稿版本去重，不能按文本去重。用两个独立操作产生两轮、同一手势只产生一轮验证。

## Migration Plan

先在共用组件内实现布局与呈现，再接入现有回执和可用动作。使用旧历史、旧模板和缺少新状态的核心回归。核心保留发送与路由协议，界面回退到上一版时仍可读取同一会话。
