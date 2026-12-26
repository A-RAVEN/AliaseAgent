# AliasAgent 交互审阅 · 2026-12-16

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。 历史材料保留原结论及限制，不作为新的取证指令。

**最值得拿掉的是那些要求用户重复决定，或者让用户以为自己做了选择、实际却没生效的控件。** 以“项目经理带编程工程师开一个群”为例，建议从聊天列表点「＋」，选群主，勾同伴，创建。默认不弹键盘。用户应该在发送第一句话时才需要打字。

[试一下建群草案](interaction-review-2026-12-16.html) · [现有手机列表截图](../openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/evidence/android-tree.png) · [现有手机聊天截图](../openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/evidence/android-home.png) · [现有桌面截图](../openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/evidence/pc-tree.png)

三位审阅者分别检查群管理、聊天、模板与设置，主审补查 Android 窄屏、连接流程和核心约束。依据为 `15a194d` 工作区的可达代码和 12 月 15 日归档的界面证据。截图中的群消息来自验收场景，不代表系统默认文案。下列 24 项为静态发现及改法，尚未用正式版逐项复现。离线示意页用示例数据，只覆盖新建群聊，不写入应用。

## 先处理会误导用户或阻断操作的 6 项

| # | 用户看到什么 | 建议和验收标准 | 核对位置 |
|---|---|---|---|
| 01 | 单成员群可以选图，发送才发现模板不支持。图片能力检查出错时，代码可能一直保持发送中 | 按能力显示附件入口。预检失败保留草稿并释放当前发送锁，移除图片后能立即发文字。测试不支持图片和请求超时两条路径 | [发送](../web/src/group/GroupView.tsx#L701) · [实际注入的发送跟踪器](../web/src/App.tsx#L1688) |
| 02 | 手机添加成员时断线会露出 WebSocket 错误，用户不知道按第二次会不会加重 | 明确显示「未提交」或「正在核对成员」。保留已选模板和改动，仅收到回执或核对后更新名单。重连不自动再加 | [添加成员](../web/src/group/GroupEditors.tsx#L145) · [发送前拒绝](../web/src/protocol.ts#L441) |
| 03 | 网关模板的「模型」输入建议和「从目录选模型」可以选同一个模型，只有后者会回填窗口和图片能力 | 留一个可搜索的选择器。匹配目录时统一回填，找不到才提供「使用自定义 ID」。保留手动覆盖并在不兼容时指出 | [模型入口](../web/src/components/TemplatesPage.tsx#L498) · [回填逻辑](../web/src/components/TemplatesPage.tsx#L278) |
| 04 | 成员的「无覆盖」和「关闭思考（空串）」值相同。网关模板空值显示关闭，实际可能自动选中间档 | 分清「跟随模板」「自动」「关闭」，显示实际生效档位。核心不能兑现的选项不展示。保存后从 CLI 和实际请求核对效果 | [成员保存](../web/src/group/GroupView.tsx#L609) · [选项](../web/src/group/GroupView.tsx#L1678) · [模板](../web/src/components/TemplatesPage.tsx#L546) · [核心选档](../rust/core-host/src/native/chat/model.rs#L29) |
| 05 | 轮数上限提示默认 100，手填 100 却被拒绝。前端允许到 100，核心显式值只接受 1–50，留空按 100 执行 | 放进高级设置，默认显示「使用默认上限（100 轮）」，点自定义才出现数字框。先统一 UI、CLI 与核心的有效范围和恢复默认语义，避免失焦即提交 | [输入](../web/src/group/GroupView.tsx#L2019) · [前端范围](../web/src/group/model.ts#L273) · [校验](../rust/core-host/src/native/store/sessions.rs#L476) · [实际默认](../rust/core-host/src/native/chat/group.rs#L813) |
| 06 | 模板列表在编辑时仍可点其他模板，可能顶掉草稿。删除无确认，连不可删的 general 都给了删除按钮 | 列表点行进入编辑，离开脏草稿时提供保留或放弃。复制、删除放「更多」，删除要确认；隐藏不可用的删除入口，被引用时给出具体原因 | [编辑与删除](../web/src/components/TemplatesPage.tsx#L356) · [行操作](../web/src/components/TemplatesPage.tsx#L796) · [删除约束](../rust/core-host/src/native/store/templates.rs#L305) |

## 再做每天都会碰到的 10 项

| # | 现状 | 建议 | 核对位置 |
|---|---|---|---|
| 07 | 「＋」直接创建 general 群，「配置新建」能选群主，却同时摊开共用说明、专属说明和追加说明 | 合并成一个「＋」。显示模板名、模型和主持人，常用模板优先。成员可多选，默认不需要键入。公告、私有说明、提示词预览收进「本次特别要求」，仍能在首轮前配置 | [两个入口](../web/src/App.tsx#L1355) · [三框](../web/src/components/PromptLibrary.tsx#L354) |
| 08 | 新群默认叫「新组」，首条消息自动取名识别的占位名却不含「新组」 | 暂用群主或团队名称，第一条有意义的文本再拟名。只改系统生成的标题，保留用户主动命名，同名时给可区分的摘要 | [创建](../rust/core-host/src/native/store/sessions.rs#L501) · [自动标题](../rust/core-host/src/native/chat/ledger.rs#L139) |
| 09 | 添加成员时已经有模板名，表单却自动聚焦显示名并全选。相同模板第二次加入还会重名 | 点模板即预览默认名，重名时建议「编程工程师 2」。点「改名」才弹键盘。提交前核对共享内容和权限，提示词、工具保持可选 | [焦点](../web/src/group/GroupEditors.tsx#L62) · [表单](../web/src/group/GroupEditors.tsx#L160) |
| 10 | 手机列表每行常驻铅笔和垃圾桶，树状缩进越深越难读。桌面鼠标已支持悬停显示 | 触屏行末只留「更多」，里面提供改名和确认删除。保留树形展开、键盘焦点和直接进入群。群类型相同时省去每行重复的「群」字 | [列表](../web/src/components/SessionList.tsx#L260) · [悬停规则](../web/src/index.css#L351) |
| 11 | 输入区已经会自动长高，仍常驻「展开输入」、帮助、模板或回复者选择，单人群另有一行添加图片 | 日常一行放附件、输入、发送。长文才露出展开。点成员名切换模板，点名用可选的 @ 列表，点名必需时明确提示 | [输入区](../web/src/group/GroupView.tsx#L1313) · [自动高度](../web/src/components/ChatDraftInput.tsx#L8) |
| 12 | 选定回复者后，发完只清文字和图片，容易把下一条也指定给同一人 | 默认仅本条生效，输入框里显示可移除的「@姓名」。需要持续指定时显式固定并持续显示，发送失败不丢原目标 | [目标与草稿](../web/src/group/GroupView.tsx#L349) · [提交](../web/src/group/GroupView.tsx#L712) |
| 13 | 桌面空闲仍有红色禁用的「取消反应链」，失败提示分散在群头和输入区 | 运行时才出现「停止本轮」，说明影响范围。失败显示在对应消息旁，给出重试或结束，错误详情按需展开 | [群头](../web/src/group/GroupView.tsx#L1026) · [错误](../web/src/group/GroupView.tsx#L1135) |
| 14 | 手机点群标题看到成员资料，点旁边「群设置」却是另一套设置。转让群主在成员面板和群设置各有一处 | 点群名进入同一张群资料页，先看到添加成员、公告、群主和工作目录。成员行直接提供转让、移除。旧群缺主仍给修复入口 | [群名和设置](../web/src/group/GroupView.tsx#L1013) · [成员](../web/src/group/GroupView.tsx#L1723) · [群主设置](../web/src/group/GroupView.tsx#L1976) |
| 15 | Android 已连接时，键盘收起后，原生栏用 44dp 显示域名和「换电脑」，再叠 Web 页头 | 连接正常时在列表显示简短电脑名或连接状态，点开查看完整地址和换机。断线或疑似连错环境时明确显示目标与恢复动作，扫描取消回到原群 | [原生栏](../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L95) · [Web 页头](../web/src/components/ChatShell.tsx#L43) |
| 16 | 列表底部常驻「移动访问」「设置」「用户」「local-user」「换头像」「恢复默认」，默认头像也能点恢复 | 底部保留头像和设置入口，头像点开再改，有自定义头像才显示恢复。PC 保留容易找到的「连接手机」，手机改为「当前电脑」，不显示身份种子 | [底部](../web/src/App.tsx#L1613) · [头像](../web/src/components/UserAvatarBlock.tsx#L83) |

## 最后整理低频设置与专业信息的 8 项

| # | 现状 | 建议 | 核对位置 |
|---|---|---|---|
| 17 | 桌面无跨群活动也显示 0 位外部参与者和 0 笔委托。展开后同时出现建子群、移动群、外部授权三套表单 | 保留父子导航和进行中的委托。空闲时把三项动作移到群菜单，选哪个才显示哪个。子群先拟名，首位成员沿用模板名。创建者权限、主持方式和目录共享必须明确 | [群协作](../web/src/group/GroupLinks.tsx#L41) |
| 18 | 只有一人仍暴露自发、并行等开关。外部群主时某些普通消息实际需要点名 | 单人直接说明谁回复。多人按实际能力显示「群主安排」或「请点名」，不能自动选择时不显示自动。并行策略留在高级设置 | [设置](../web/src/group/GroupView.tsx#L1995) · [路由](../rust/core-host/src/native/chat/group.rs#L830) |
| 19 | 查看成员时用量分项、完整请求、压缩版本和执行过程堆在同一页 | 默认显示当前工作、最近交付和简要用量。按次展开「执行记录」和「上下文详情」，保留原始内容、精确用量和复制 | [成员视图](../web/src/group/GroupView.tsx#L1824) · [原始上下文](../web/src/components/RealContextView.tsx#L11) |
| 20 | 生成手机二维码前先看到预留子域名；正常连接时也可直接应用设置并重连，旁边就是关闭远程访问 | 首屏按状态只突出「开启移动访问」「连接手机」或「恢复连接」之一。改域名、客户端路径放高级设置。设置没变时不提示应用，明确区分关面板和断开全部设备 | [移动访问](../web/src/components/MobileAccess.tsx#L136) |
| 21 | 新建网关模板要经过窗口、输入类型、压缩百分比和整套工具清单。部分能力由运行时自动附加 | 首屏展示名称、模型、职责与记忆风格。已知参数沿用目录，缺失时才要求补充。权限用摘要，但文件写入、命令执行始终可见。自动附加的工具不做假开关 | [模板](../web/src/components/TemplatesPage.tsx#L572) · [工具](../web/src/components/TemplateToolLibrary.tsx#L35) · [核心](../rust/core-host/src/native/chat/model.rs#L163) |
| 22 | 选中记忆风格后出现多个编辑与删除动作，修改共享风格会影响其他模板，外层取消不能撤销 | 默认只选风格，提供「只调整此模板」。全局操作进入「管理风格」，保存前显示受影响模板。保留可修改、删除和跨服务提醒 | [记忆风格](../web/src/components/MemoryStyleEditor.tsx#L80) |
| 23 | 本地外部 Agent 有命令路径和毫秒超时字段，编辑网关时已有密钥仍出现空密码框。各行常驻探测、编辑、删除 | 自动发现成功时显示可用状态；失败时展开路径。已有密钥显示「已设置 · 更换」。只在失败时突出重试，手动刷新和确认删除放更多 | [服务连接](../web/src/components/ProvidersPage.tsx#L269) · [行操作](../web/src/components/ProvidersPage.tsx#L409) |
| 24 | 新建角色卡一次出现 7 个文本区，工具能力还要逐行输入精确名称 | 先给名称和正文，摘要可从首句生成后修改。标签用选项，能力从已有工具列表勾选。职责、交付和进阶结构按需补充，保留无法识别的旧值供修正 | [角色卡](../web/src/components/PromptLibrary.tsx#L159) · [能力匹配](../rust/core-host/src/native/store/prompts.rs#L400) |

## 如何落地

1. **先修可复现的错误。** 为 01、03–06 各补一个能暴露旧行为的回归场景。02 已由 [断线恢复提案](../openspec/changes/archive/2026-12-19-stabilize-mobile-tunnel-recovery/proposal.md)覆盖，避免重复设计。
2. **第一批界面改动围绕建群、加人、发第一条消息。** 修订 [现有创建流程提案](../openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/proposal.md)，移除仍以单聊、空群为基础的验收项。根群 [当前只创建群主](../rust/core-host/src/native/store/sessions.rs#L509)，一次邀请多人应由核心统一校验并原子提交，或明确给出已加入名单和只补失败成员的路径，避免重复建群。CLI 需要能完成同样的操作。
3. **第二批收起低频管理项。** 15、20 与 [配对引导提案](../openspec/changes/archive/2026-12-17-clarify-mobile-pairing-recovery/proposal.md)合并。其余设置按用户目标分组，不把所有字段堆进另一个「高级」长表单。

建议用三个任务验收。普通建群和按模板加人全程无需手填，只有主动改名才弹键盘。日常发消息不要求理解反应链、模型目录或上下文预算。授权变更、共享范围、删除与断开设备仍清楚可见，失败后用户知道哪些操作已经生效。
