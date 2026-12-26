# 聊天工作区实测

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。


| 现场 | 改前原图 | 改后原图 | 对同一条回复的观察 |
| --- | --- | --- | --- |
| Windows 宽屏 | [改前](mouse/r3-pc-before.jpg) | [改后](mouse/r3-pc-after.jpg) | general 最近的长回复均占三行，三次工具调用均占一条摘要。新版把群反应开关和轮数收入群设置。小周的暂停卡由横贯消息列缩到靠左，general 的「已回复」另占一行。 |
| Android 竖屏，收键盘 | [改前](mouse/r3-phone-before.jpg) | [改后](mouse/r3-phone-after.jpg) | 两版都能读完 general 六行回复，单行工具摘要可见。新版顶栏增加群设置；小周的暂停卡从约 124 像素缩至约 82 像素。草稿均停在「提交结论」，新版可以点「展开输入」。 |
| Android 竖屏，弹键盘 | [改前](mouse/r3-keyboard-before.jpg) | [改后](mouse/r3-keyboard-after.jpg) | 时间线对齐到底部后，旧版能读到六行中的末五行及部分首行，新版六行都在阅读区内。新版收起地址栏，能看见 general 的作者行和部分工具摘要。小周的暂停操作、草稿末行、发送按钮和 Android 系统键盘同屏。 |

在同一运行中的隔离核心上复拍了 6 张原图。桌面为 Windows WebView2（2048 × 1232），手机为已配对的 Android 15 模拟器原生 WebView（392 × 875）。前后分别加载 08dfa60 和本 change 的 Web 与 Android 构建。使用同一条群消息「@general 布局复验 R3」、同一次工具活动和暂停步骤。两个客户端都重新打开 Hi 群、卷到消息底部；PC 保留自动选择和空草稿，手机选中 general，八行草稿和光标末行一致。移动端使用原生英文软键盘和系统粘贴菜单。中文候选词点选仍待单独验收。[布局与草稿原文](layout.md)

PC 宽屏、手机收键盘的布局判定均通过。手机弹键盘的同屏可读性通过；设计表的中文候选交互待验（任务 4.2）。图片比较任务只核对上述现场条件并登记结论。

第一轮 R 的键盘图保留备查。当时改前有临时回执，收键盘时草稿滚动位置也不同，不能用它推断新版多出了五行阅读空间。[第一次改前](mouse/keyboard-before.jpg) · [第一次改后](mouse/keyboard-after.jpg)

## 鼠标操作记录

设备和前置条件同上。编号沿用[完整的 162 项操作索引](checklist.md)。下表只登记这次在对应设备上看到的结果。

| 编号 | 界面、操作和核对结果 | 实际画面 |
| --- | --- | --- |
| L02、L06 | Windows 原生窄窗打开 D，用标题栏最大化，再还原。两次布局切换后仍停在 D，模板选择保留。 | [窄窗](mouse/pc-narrow-d.jpg) · [最大化](mouse/pc-wide-d.jpg) · [还原](mouse/pc-restored-d.jpg) |
| L01、L07 | Android 从应用列表启动，通过原生连接页进入隔离核心，无需再次扫码。 | [连接](mouse/android-connected.jpg) |
| L10、S17 | 手机在群草稿内点系统文本菜单粘贴八行。展开时曾收起键盘，修复后重测，键盘保持展开。点击屏内发送键可发出八行。 | [收键盘展开全文](mouse/phone-expanded.jpg) · [修复后保持焦点](mouse/phone-expanded-ime-fixed.jpg) · [长草稿和键盘](mouse/phone-long-ime.jpg) · [发送后](mouse/phone-auto-sent.jpg) |
| S06、G24、G25 | PC 展开输入、通过粘贴菜单输入八行，自动发送。Android 从小周成员页返回，看到桌面发来的八行以及本机仍保留的草稿；在手机点名 general 发出自己的草稿。两次有意发送分别出现。 | [展开编辑器](mouse/pc-editor-expanded.jpg) · [PC 编辑](mouse/pc-draft-eight.jpg) · [PC 发送](mouse/pc-group-sent.jpg) · [手机收到桌面消息](mouse/phone-pc-message-draft.jpg) · [手机点名发送](mouse/phone-named-sent.jpg) |
| G15–G18 | 手机点击群设置，确认未指定群主、两个反应开关和轮数上限可见。复测修复后的群主说明可换行读完。此图验证入口和排版，未逐个变更配置。 | [群设置](mouse/phone-group-settings.jpg) |
| G26、G27、G29 | R 的工具和长回复属于 general，另一个暂停步骤属于小周。手机点小周姓名进入其详情。PC 从暂停卡发起重试；后续手机在暂停卡执行「结束此步骤」，卡片变为已结束。重试的服务端次数另见自动化记录。 | [PC 动作前](mouse/pc-after.jpg) · [PC 点击重试](mouse/pc-retry-result.jpg) · [手机成员详情](mouse/phone-member.jpg) · [手机结束步骤](mouse/phone-step-ended.jpg) |
| G22、G23 | PC 点击工作目录摘要，原地展开完整路径。手机进入 workspace-alpha 并取消，再选 workspace-beta 保存；PC 读到 beta 的完整路径，从同级目录改为 alpha 后重开确认。 | [PC 目录全文](mouse/pc-path.jpg) · [手机查看全文](mouse/phone-path.jpg) · [手机取消](mouse/phone-dir-cancel.jpg) · [手机保存](mouse/phone-dir-saved.jpg) · [PC 读回](mouse/pc-read-phone-dir.jpg) · [PC 选择](mouse/pc-dir-siblings.jpg) · [PC 再次打开](mouse/pc-dir-reopen.jpg) |
| S10、S16、L09 | Android 单聊从输入区模板选择器的右下边缘点开，列出 general、C，未误发。顶部打开提示词后用 Android 系统返回键回到同一会话。 | [单聊](mouse/phone-single.jpg) · [模板](mouse/phone-template-options.jpg) · [提示词](mouse/phone-prompt.jpg) · [返回](mouse/phone-prompt-back.jpg) |
| N09、S18、S19、V08 | Android 打开系统选图器并取消，重新打开后选择测试图片。待发缩略图下提示当前模板只能收文字；鼠标点「按文字发送」后出现已完成回执。打开历史附件，可看见原图及本次只给模型文字的说明。重新选图后，手机切换模板仍保留草稿原图，再切回并移除草稿附件；PC 同步显示原消息。 | [系统选图](mouse/phone-file-picker.jpg) · [取消](mouse/phone-picker-cancel.jpg) · [发送前](mouse/phone-attachment.jpg) · [发送后](mouse/phone-text-confirm.jpg) · [历史原图](mouse/phone-image-history.jpg) · [保留待发原图](mouse/phone-template-changed.jpg) · [移图](mouse/phone-attachment-removed.jpg) · [PC 同步](mouse/pc-mobile-attachment.jpg) |
| L03、L04 | 桌面先错过 6px 分隔条并选中了正文；重新定位后分别拖宽了会话侧栏、成员栏。拖动后仍选中 Hi，时间线和输入框可见。 | [会话侧栏](mouse/pc-sidebar-drag.jpg) · [成员栏](mouse/pc-member-drag.jpg) |
| G22、G23 | 桌面选定 workspace-alpha 后，仍打开群详情的手机同步显示同一末级。 | [手机读回桌面目录](mouse/phone-dir-crosscheck.jpg) |
| T05、S10、S19 | 修复前，PC 派生模板后，已连接手机只能在设置中看见它。修复后，手机停在 D 的待发图片上，PC 再次派生 vision-live。手机直接打开下拉即看见新模板，选中后缩略图保留、降级提示消失，发送成功。 | [PC 原模板](mouse/pc-vision-template.jpg) · [手机设置清单](mouse/phone-vision-config.jpg) · [手机待发](mouse/phone-before-template-update.jpg) · [桌面新增](mouse/pc-new-vision-live.jpg) · [手机清单](mouse/phone-live-catalog.jpg) · [切换后](mouse/phone-vision-ready.jpg) · [发送后](mouse/phone-vision-sent.jpg) |
| S18–S20 | 在 PC 从历史缩略图右键复制图片，在输入框右键粘贴。分别观察文本模板预检和读图模板的正常发送。对同一草稿连续双击发送，只新增一个接收端请求和一条公开图片消息。 | [文本模板](mouse/pc-attachment-paste.jpg) · [读图模板](mouse/pc-vision-draft.jpg) · [双击后的回执与消息](mouse/pc-image-double-click.jpg) |

在 R3 的 Android 暂停卡上点击「重试此步骤」。小周随后公开回复，两位成员分别显示「已回复」，八行草稿仍停在末行。点击前记录模型日志字节偏移 1035；点击后仅追加一对记录，工具目录带小周独有的 list_dir，返回 group_react，未出现 general 请求或 read_file 执行。[点击前](mouse/r3-phone-after.jpg) · [点击后](mouse/r3-phone-recovered.jpg)

同一群两端各编辑一份八行草稿，切入小周的成员视图，展开、关闭「已保存的提示词」并返回。手机通过屏幕键盘将首尾改为「资料来源a」「提交结论b」，展开编辑时可分别在草稿与时间线内滚动。桌面在首尾追加「（桌面）」。各点击发送一次，对端均读到八行。只读核对隔离核心：两份完整正文分别对应一条公开用户消息，序号 84、87，各有一笔 completed 回执。部分操作图左上角可见 Windows 屏幕键盘边缘，未遮住草稿、回执或消息。[手机编辑末行](mouse/r3-phone-tail-edit.jpg) · [手机提示词](mouse/r3-phone-member-prompt.jpg) · [返回后的手机草稿](mouse/r3-phone-edited-return.jpg) · [手机单击发送](mouse/r3-phone-edit-send.jpg) · [手机自己的历史](mouse/r3-phone-edit-history.jpg) · [桌面收到手机正文](mouse/r3-pc-edited-crosscheck.jpg) · [桌面编辑](mouse/r3-pc-edits.jpg) · [桌面提示词](mouse/r3-pc-member-prompt.jpg) · [返回后的桌面草稿](mouse/r3-pc-edit-return.jpg) · [桌面单击发送](mouse/r3-pc-edit-sent.jpg) · [手机收到桌面正文](mouse/r3-phone-pc-crosscheck.jpg)

R4 的两名成员分别收到正常模型回复和测试网关的 HTTP 400。两端均标出「小周 · 失败」「general · 已回复」，页底给出失败人数与查看详情的入口。桌面的用户发送回执仍写「已完成」；这是消息已提交，成员的执行结果在下面单独显示。[Windows 群时间线](mouse/r4-pc-result.jpg) · [Android 群时间线](mouse/r4-phone-result.jpg)

模型夹具在隔离的 19368 端口记录每个请求末条用户消息的块类型，未记录图片内容。三个连续现场动作分别为 Android 明确按文字发送（一次，text）、Android 读图模板发送（一次，text,image）、Windows 双击发送（一次，text,image）。[手机文字回执](mouse/phone-text-receiver.jpg) · [接收端原始记录](model-inputs.txt)

S20 已在两个客户端实测查询先于原请求、受理后丢最终回执、读文件后模型失败。修复了原生双击发送意外触发停止的问题。每次保留原附件和新草稿。只读核对核心，每次只有一条公开用户消息和一个 read_file 调用标识。[双端截图与接收端记录](network.md)

## 输入框自动增高补验

Windows 壳内用鼠标粘贴四行，在单聊追加第五行，在群聊撤销粘贴。Android 15 模拟器的已配对客户端使用系统编辑菜单粘贴同一段文字，再用鼠标点击软键盘的回车键和字母键。两端均能完整显示四行；继续输入时框内滚动，发送按钮保持可见。

| 界面 | 截图 |
| --- | --- |
| Windows 单聊 | [空草稿](mouse/composer-grow-pc-empty.jpg) · [四行](mouse/composer-grow-pc-four.jpg) · [第五行](mouse/composer-grow-pc-five.jpg) |
| Windows 群聊 | [四行](mouse/composer-grow-pc-group-four.jpg) · [撤销后缩回](mouse/composer-grow-pc-group-shrink.jpg) |
| Android 单聊 | [四行与系统键盘](mouse/composer-grow-android-single-four.jpg) |
| Android 群聊 | [空草稿](mouse/composer-grow-android-empty.jpg) · [四行](mouse/composer-grow-android-four.jpg) · [第五行](mouse/composer-grow-android-five.jpg) · [收起键盘](mouse/composer-grow-android-portrait.jpg) |

## 验收状态

三组同条件原图已复拍，真实软键盘下的阅读、编辑行和发送键已核对。中文输入法候选确认仍待验。[自动化记录](automation.md)

Windows 和 Android **全量逐项鼠标验收尚未通过**。Windows 原生选择器内的选图与取消、受理前明确拒绝后的重试与放弃、中文输入法候选确认等仍需补证。桌面原生选择器曾因隔离账户没有 Desktop 目录弹出系统提示，已补建测试目录。鼠标助手将该模态识别为另一个 WebView2 进程，重新激活后仍拒绝点击，未将这项登记为通过。[最初的提示](mouse/pc-picker-dialog.jpg) · [补齐目录后的正常选图窗口](mouse/pc-picker-current.jpg)

其余未在本表列出的原矩阵操作按平台保留待验。
