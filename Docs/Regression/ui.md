# 桌面、Web 与移动端真实产品回归

**禁止额外采集对话数据。** 在唯一开发版通过同仓 AliasAgent CLI 直接读原群。禁用另开监听、轮询抓取、导出原文、另存快照、加埋点、复制数据库和自建采集框架。涉及 Agent 行为逐个成员核 `group.view`，再以 `message.query(privateMemberId)` 对照同一次调用、参数及返回，按需核对 `group.task.get`、`group.work.get`。禁止仅凭前端消息或截图判定过程。截图只验界面，按 [测试规范](../TESTING.md) 记录原群、成员、原件定位和限制。

本页是**用例定义**，没有执行结果。保留[初版 GUI 清单](../../openspec/changes/archive/2026-12-19-add-android-mobile-client/gui-parity.md)全部 162 个编号，更新操作与判据，后续增量另编号。旧方法、旧截图和通过数均不可复用。每个 ID 单独核对，每行内并列的动作、状态、角色、平台都分支记录。历史入口已替换时验证新入口和读取兼容性，不能因入口消失撤下原需求。

## 如何使用

1. 记录版本、端、配置作用域和可用前提。仅用 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` 配套 Web、核心、CLI 和 `%USERPROFILE%/.aliasagent-dev`。核实加载路径、根、端口、归属与登录状态。正式版不在测试范围。使用现存窗口或按仓库规则从启动起监控 `desktop.alert`，有异常弹窗优先修复。不得通过切根、启动第二份应用、改库或抹掉设置制造首启。禁止删除、隐藏、迁移任何真实验收记录。
2. 操作统一经 `rust/core-host/target/debug/aliasagent.exe --profile dev --port <开发端口> call <方法>`，参数从标准输入提供 UTF-8 JSON 对象，无参数用 `--empty`。同版本 `methods <方法>` 给出字段示例。先用 `core.ping`、`session.list`、`group.list`、`template.list` 定位对象。用 `workspace.show` 定位已支持的编辑器或资源，`workspace.inspect` 核对选中对象。保存后使用对应读接口及同一真实窗口重新打开核对。只读截图与本轮操作同根同对象。每个测试只需一次真实操作，合并同次断言。按用户此次要求执行全量新回归，历史成功不抵扣。
3. 记录格式为 `用例 ID / 分支 / 构建 / 平台 / 前提 / 操作定位 / GUI 终态 / 原件定位 / 结果与限制`。每行“操作”给出待覆盖的用户行为，禁止用鼠标、Computer Use、浏览器驱动、ADB 输入或其他自动化操作应用。CLI 写数据后看真实界面只能验证展示，不能据此判定键盘、点击、拖动、扫码等交互已验。需要人工交互且无 CLI 入口的行为保留覆盖边界，不作为当前执行指令。
4. 每行按预期逐项核对，任何不符、意外弹窗、越权、重复执行、错误结果被成功提示覆盖或新原件丢失均失败。缺前提和证据记录未验及影响，不得认定全量通过。未实际命中预期分支不得借其他分支结论代替。协议、单元、组件和故障注入结果独立记录。
5. 本页通用前提标记如下。多个标记同时适用。PC 表示本机通用前提。PC 与移动共用的页面每项各留一条平台记录，移动均额外受 N 限制。无标记也只执行当前获准且有实际 CLI 入口的部分。
   - **I** 为输入、导航、原生交互或界面状态分支。仅在生产 CLI 具有对应动作且可观察时实测。仅有组件入口时只报组件结果。
   - **S** 为需既有获准服务、执行器、账号、素材、费用或外发权限的路径。用目标服务与模型，禁止替代服务、脚本代答或新增登录。只用本轮可安全调整且可恢复的对象，禁止覆盖个人凭据。
   - **N** 为移动端、隧道、配对或网络环境。未提供手机、现存获准配对或指定服务时仅记录范围。模拟器、手机浏览器、Android 应用分别计。不得让用户扫码、确认或撤销现有配对。
   - **B** 为保护边界。涉及清除、注销、切换实例、退出已有运行进程、首启、破坏性故障、发布或未经授权的环境改变，只留功能定义和限制。不得执行受禁操作。一次性清理只按独立用户本人授权流程，不能借回归删除任何对话。
   - **F** 为真实错误前提。只有自然出现或由现有合法非破坏入口可确定触发时，才按真实错误判定。不得打断用户服务、篡改记录或反复请求直至发生。

## 窗口、导航、连接

桌面壳和 App.tsx、layout、ChatShell、PanelSeparator、ConnectionBadge。核对 core.ping、workspace.show/inspect、send.status。L12–14 仅 Windows。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| L01 | I | 打开或恢复应用 | 真实开发版窗口加载，显示正确环境和连接状态，已有授权客户端返回原电脑 |
| L02 | I | 改变窗口尺寸 | 由双栏缩至窄栏再恢复，检查已选会话与当前面板 |
| L03 | I | 调整会话侧栏宽度 | 宽屏拖动分隔条，窄屏验证对应的独立列表入口和返回 |
| L04 | I | 调整成员面板宽度 | 宽屏拖动成员分隔条，窄屏打开成员全页并返回 |
| L05 | I | 最小化和还原应用 | 从桌面任务栏或 Android 最近任务切回，检查会话内容与草稿 |
| L06 | I | 最大化和恢复桌面窗口 | 用系统窗口控件切换，Android 验证旋转或可用分屏下完整显示 |
| L07 | I B | 关窗重开与进程重开分开 | 关窗保留后台工作，正常重开后列表、原群和已提交记录仍可查 |
| L08 | I | 从会话返回列表 | 选一个会话，用屏内返回或相应桌面列表交互，检查选中状态 |
| L09 | I | 用系统返回退出最上层界面 | 连续返回弹窗、子页和会话，检查每次仅退出一层 |
| L10 | I | 键盘展开时操作底部按钮 | 输入长草稿并滚动至保存或发送按钮，验证键盘收起后状态 |
| L11 | I S F | 后台回到前台并重连 | 短暂无网后核对最新聊天，待确认消息在原群只落一次 |
| L12 | I | 从 Windows 托盘打开桌面窗口 | 从托盘打开窗口，核对桌面窗口可见 |
| L13 | I B | 从 Windows 托盘退出应用 | 核对电脑上的应用及其拥有的核心和隧道是否退出 |
| L14 | I B F | 在核心退出后重新启动核心 | 用桌面壳重启核心，核对桌面恢复连接 |

## 首启向导

Wizard、ConfigurationPageLoad。config.get/save、template.list/save、provider.probe。当前唯一根已有配置时仅登记首启边界。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| W01 | B I S | 首启本地 Codex | 发现已获准执行器，显示状态和默认模板，缺授权不自动打开登录 |
| W02 | B I S | 首启 HTTP Provider | 已获准连接的探测结果、目录与所选模型相符，密钥不回显 |
| W03 | B I S F | 处理向导连接失败并重试 | 错误地址失败后修正，核对表单保留与重新探测成功 |
| W04 | B I S | 返回上一步修改配置 | 探测成功后返回，改连接参数重新探测 |
| W05 | B I S | 选择模型和输入模态并启动 | 完成向导，核对默认模板、模态与会话可发送 |

## 电脑与远程入口

MobileAccess、rust/core-host/src/native/mobile、mobile.rs。CLI 对应 `mobile status/probe/enable/apply/disable/pair/revoke`，不得绕过 CLI 调 /mobile-control/。配对及撤销按 B 限制执行。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| M01 | N I | 查看移动访问状态 | 读当前公网地址、隧道状态与设备列表，验证返回 |
| M02 | N I S | 设置动态地址并开启 | 用授权测试隧道，子域名留空，核对地址与启用状态 |
| M03 | N I S | 设置预留域名与地区 | 填授权测试域名并选择地区，核对重读的配置 |
| M04 | N I S | 指定 cpolar 可执行文件 | 展开高级设置，用测试环境可执行文件路径，重读核对 |
| M05 | N I S | 打开 cpolar 预留域名管理 | 点击页内链接，核对浏览器目标与返回应用 |
| M06 | N I B S F | 修改活动隧道设置并重连 | 应用新设置，核对断连提示与新入口状态 |
| M07 | N I B S | 配对二维码展示边界 | 仅定义码图、可用链接和倒计时的一致性，不发起配对，不记录有效二维码或地址中的凭据 |
| M08 | N I B S | 配对链接识别 | 仅在获准配对条件下核对目标电脑与设备身份，页面不泄漏邀请内容 |
| M09 | N I B S | 邀请到期与再生成边界 | 旧二维码到期后失效，新邀请独立计时。本轮不生成邀请码 |
| M10 | N I B S | 撤销另一台设备的边界 | 应仅影响目标设备，电脑本机仍可用。本轮不撤销任何设备 |
| M11 | N I B S | 当前设备失效和恢复提示 | 已失效设备不可读取群数据，说明重新配对与暂时断线的区别，不发起配对 |
| M12 | N I B S | 关闭远程访问的状态 | 入口关闭时远端无法访问，本地聊天保持可用，不变更已有配对 |

## Android 原生

android/app/src/main/java/com/aliasagent/mobile 下 MainActivity、ScannerActivity、PairingAddress、ImageSelection。和浏览器访问分开。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| N01 | N I B | 授权或拒绝相机权限 | 首次扫码拒绝后在系统设置恢复，重新打开扫描器 |
| N02 | N I B | 有效配对码识别 | 识别目标电脑且结果只供对应应用，当前不触发扫码 |
| N03 | N I F | 扫描无效或过期二维码 | 核对可读错误和继续扫码入口 |
| N04 | N I | 取消扫描 | 返回换机前的原电脑或首次接入界面 |
| N05 | N I B | 切换到另一台电脑 | 用第二测试入口，核对正确的会话和身份 |
| N06 | N I F | 换机失败后返回原电脑 | 错误测试入口触发失败，返回原连接 |
| N07 | N I | 重新连接已配对电脑 | 重启应用或临时中断，核对无须重新配对 |
| N08 | N I F | 从接入失败页重试 | 目标入口恢复后重试，核对工作区成功显示 |
| N09 | N I | 从文件选择取消返回 | 打开 Android 图片选择器再取消，核对草稿保留 |
| N10 | N I | 从系统选图返回应用 | 测试图库选择图片，核对待发送预览 |
| N11 | N I | 打开外部 HTTPS 链接 | 核对 Android 交给系统浏览器，返回后原会话可用 |

## 服务与默认模型

ProvidersPage、ModelSearch、ImageModelPicker、VideoModelPicker。config.get/save、provider.probe/probeFetch、imageGeneration.setDefault。禁止记录密钥。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| P01 | S I | 打开并关闭 Provider 配置 | 从设置菜单进入，窄屏返回原处，原会话与草稿仍在 |
| P02 | S I | 新增 HTTP 服务 | 已获准真实地址保存后目录可读，凭据不回显，禁止假密钥替代连接成功 |
| P03 | S I | 编辑 HTTP 服务 | 本轮专用服务保留既有密钥设置，读取时脱敏，无授权不改现有服务 |
| P04 | S I | 重命名 Provider | 用被测试模板引用的 Provider，核对引用同步迁移 |
| P05 | S I | 新建 Codex Provider | 选择本地执行方式，配置命令和超时并重读 |
| P06 | S I | 编辑 Codex Provider | 改启动或关闭超时，核对字段保存，HTTP 字段切换正确 |
| P07 | S | 手动探测 Provider | 确认探测状态、模型目录与结果信息 |
| P08 | S I F | 修正 Provider 保存或探测错误 | 制造可恢复错误，修正后检查重新成功 |
| P09 | S I | 取消 Provider 修改 | 保留原配置，重开检查 |
| P10 | S I | 删除 Provider | 先验证被引用时的错误或限制，再删无引用测试项 |
| P11 | S I | 设置全局图片模型 | 展开全局工具设置，选目录模型并保存重读 |
| P12 | S I | 录入全局自定义图片模型 | 手填测试模型，核对来源和当前值 |
| P13 | S I | 清除全局图片模型默认值 | 保存继承或空配置，重新打开核对 |

## Agent 模板

TemplatesPage、TemplateToolLibrary、ModelSearch、avatars。template.list/save/patch/derive/delete、workspace.show 的 templateEditor。只改本轮自建模板。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| T01 | I | 打开并关闭模板配置 | 从设置菜单进入，核对回退位置与按钮可滚到 |
| T02 | S | 创建 HTTP 模板 | 配置 Provider、模型、思考档、上下文、正文和模态并重读 |
| T03 | S | 创建 Codex 模板 | 选本地 Provider、模型和档位，检查目录不可用时的手填入口 |
| T04 | PC | 编辑模板基础参数 | 编辑系统提示、窗口或压缩阈值，核对已保存值 |
| T05 | PC | 修改输入模态 | 添加及撤回图片模态，核对会话中的选图可用性 |
| T06 | I | 上传模板头像 | 选择图片并保存，检查列表及新会话显示 |
| T07 | I | 清除模板头像 | 重开编辑核对已清除并恢复身份图案 |
| T08 | I | 搜索与筛选工具 | 按名称和用途查找，展开分类并检查匹配项 |
| T09 | I | 单选和移除工具 | 选工具后从已选区移除，保存重开核对 |
| T10 | I | 批量选择与取消工具 | 含混合选择和筛选时，检查未匹配工具的状态 |
| T11 | I | 保存空工具配置 | 清空已选并保存，重新打开应显示空 |
| T12 | S I | 配置模板图片生成模型 | 开启图片工具后选目录或自定义值，验证覆盖及恢复继承 |
| T13 | PC | 从已有模板派生 | 核对自由正文、工具和固定素材引用，另存测试模板 |
| T14 | I | 取消模板编辑或派生 | 改过表单后取消，重读确认没有创建或修改 |
| T15 | I F | 处理模板保存失败 | 用可恢复无效字段触发错误，修正后保存成功 |
| T16 | PC | 模板删除保护 | 被引用或受保护的模板不误删，无引用新模板删除后列表与选项一致 |

## 场景与提示词

PromptLibrary。scene.list/create、prompt.search/read/save/publish/archive/preview/snapshot。发布共享素材需授权。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| R01 | I | 进入场景素材库并返回模板 | 检查关闭与系统返回均回到模板配置 |
| R02 | PC | 创建与切换场景 | 建立本轮场景，切到共享库再切回，无素材串用 |
| R03 | PC | 搜索场景素材 | 检索命中，无结果时改关键词恢复 |
| R04 | PC | 新建角色卡 | 填正文、标签、职责、交付、能力，保存后读回 |
| R05 | PC | 新建提示词片段 | 选片段类型，保存并查看完整正文 |
| R06 | PC | 修订已有素材 | 创建新版本并查看正文，核对旧版本仍可按版本读取 |
| R07 | S | 发布素材到共享库 | 从测试场景发布，切到共享库检索并打开 |
| R08 | PC | 归档素材 | 归档测试条目，检查列表与按版本引用的行为 |
| R09 | I | 取消素材编辑 | 退出新增或修订，重读原内容 |
| R10 | I | 绑定模板角色卡与片段 | 选择场景、读取指定版本并分别加入，保存后读回 |
| R11 | I | 重新排列绑定片段 | 上移和下移相邻片段，核对组合正文顺序 |
| R12 | I | 解除素材绑定 | 移除角色卡和片段，保存后复读 |
| R13 | I F | 处理素材写入失败及恢复 | 用验证错误触发失败，保留编辑正文并重试 |

## 用户头像

UserAvatarBlock、avatars。profile.save、config.get 与聊天回显，优先使用本轮有授权可恢复的个人设置。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| A01 | B I | 修改用户头像 | 选择一张测试图片并保存，核对会话和侧栏头像 |
| A02 | B I | 恢复用户默认头像 | 清除上传，核对侧栏与气泡恢复身份图案 |
| A03 | B I F | 处理头像失败状态 | 使用无效文件或临时故障，检查错误消息与重试 |

## 会话、工作区与发送

SessionList、ChatScreen、ChatDraftInput、Composer、FolderPickerDialog、MessageList、chat、workspace。新建走群主负责的单成员群。旧单聊仅按实际兼容入口核验，不造旧库。group.create、session.rename、group.member.update、workspace.listDirs、group.setWorkspace、group.send、send.status、agent.cancel、message.query、context.detail。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| S01 | PC | 新建单成员群 | 选择群主模板，一次创建得到唯一群主，输入区可用 |
| S02 | PC | 新建时设置群主与共同说明 | 打开新建群编辑器，选模板和名称并设置公告，核对保存后的群、成员与提示 |
| S03 | PC | 预览模板组合内容 | prompt.preview 读取指定版本，缺能力有提示，无新增群和额外发布 |
| S04 | I | 取消配置新建 | 填写后取消，核对列表没有多出会话 |
| S05 | F | 创建失败再恢复 | 真实校验失败不创建空群，修正后创建一次。断线未知先按原请求查回执 |
| S06 | I | 切换会话并恢复草稿 | 两个会话各写不同草稿，切回核对对应内容 |
| S07 | PC | 重命名会话 | 改名后选中仍指向同一群，历史不变 |
| S08 | I | 取消重命名 | 核对原名和选中位置 |
| S09 | B I | 删除会话边界 | 取消保留原入口，删除正向结果仅核对本人明确执行的授权清理，关联群不误删 |
| S10 | PC | 切换会话成员模板 | 单人群修改群主模板，旧单聊按可用入口核对，工具、模型变更，旧历史仍归原身份 |
| S11 | F | 处理模板切换失败 | 测试不可用模板，核对错误及原模板保持 |
| S12 | PC | 设置工作目录 | 选择 PC 上已有可访问的目录，重进显示相同绝对路径，验证默认目录恢复 |
| S13 | I | 用目录选择器地址和面包屑导航 | 检查上一级、直接输入目标路径和 Windows 此电脑盘符 |
| S14 | F | 处理工作目录错误 | 尝试无效路径，核对失败反馈，再选有效目录保存 |
| S15 | I | 取消工作目录选择 | 选择不同路径后取消，核对原路径未变 |
| S16 | S | 发送文字 | 核对用户消息、进度、流式结果及最终回复，无重复气泡或内部事件冒充正文 |
| S17 | S I | 输入换行和提交 | 测试多行文本及输入法确定候选，核对最终发送次数和正文 |
| S18 | S I | 管理待发图片 | 选择测试图、取消选图、移除附件、再发送并检查落地缩略图 |
| S19 | S I | 使用不支持图片的模板 | 附图后验证提示与恢复途径 |
| S20 | S I F | 发送失败后的重试 | 查原发送结果再重试，核对草稿、附件不丢及消息不重复 |
| S21 | S I F | 从缺工具提示切换模板 | 用缺工具模板测试可见提示，切换后发送 |
| S22 | S I F | 缺工具提示到模板 | 仅可达时编辑本轮模板，重新进入原成员核对何时生效，不暗改实例或授权 |
| S23 | S | 停止生成 | 真实进行中取消，状态最终结束，不影响下次发送，未完成内容可追溯 |
| S24 | S I F | 停止请求失败 | 真实错误可辨认，重新查原发送状态，不误报停止成功或重发 |
| S25 | S I | 翻阅历史与回到底部 | 加载更早消息并核对滚动位置，再用按钮回到底部 |
| S26 | S I | 检查上下文用量 | 打开用量页或占用环，核对分段、合计和缺少拆分提示 |
| S27 | S I | 读取并核对真实上下文 | 逐次定位请求，按需展开实际输入，核对原件与筛选范围。复制控件仅查可达性，禁止另存或导出 |
| S28 | S I F | 重试真实上下文读取 | 测试读取失败后恢复，核对最终正文 |
| S29 | PC | 打开已保存的实例提示词 | 验证创建时固定的正文、素材版本和实例说明 |
| S30 | S F | 技能加载失败提示 | 使用无效技能引用时能辨认名称和失败，不误报加载成功 |

## 群聊与成员

GroupView、GroupEditors、GroupActivityRow、GroupProcessRow、WorkEvents、usePrivateHistory。group.create、group.create.status、group.update、group.member.add/update/remove、group.owner.transfer、group.send/chain/view、group.task.get、group.work.get、message.query。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| G01 | PC | 建群必须有群主 | 无群主无效请求不落空群，有群主创建成功且默认可直接使用 |
| G02 | PC | 按配置新建群聊 | 填群公告，创建后在群详情核对 |
| G03 | PC | 重命名群聊 | 保存测试名称并重开核对 |
| G04 | B I | 删除群边界 | 取消不改变记录，受依赖保护的群不误删，正向清理仅核对本人已授权的操作 |
| G05 | I | 查看成员及历史状态 | 有成员、已移除及存量空群分别验证，缺旧样本不得新造空群 |
| G06 | S | 新增普通成员 | 选择模板与默认建议名，核对成员卡及可发言 |
| G07 | PC | 邀请成员并设置专属说明 | 使用可选实例覆盖，核对归属和生效正文。角色卡及片段绑定另从模板入口检查 |
| G08 | I | 取消新增成员 | 改过草稿后取消，核对数量和重新打开的初始状态 |
| G09 | I F | 从新增成员失败恢复 | 测试重复名或其他可恢复错误，修正后核对 |
| G10 | PC | 编辑成员模板 | 更换模板并保存，重新打开核对生效结果 |
| G11 | PC | 编辑工具子集 | 范围只能收紧，重开核对实际目录、空集和恢复默认 |
| G12 | S | 编辑成员提示词追加 | 保存后读回并检查上下文 |
| G13 | S | 编辑成员思考强度 | 按模板目录选档位，保存并重读 |
| G14 | PC | 移除成员 | 确认卡标记、旧记录可查、输入不再允许选该成员 |
| G15 | PC | 转让群主与拒绝清空 | 转让后徽标、路由与权限同步，禁止无群主、移除唯一群主 |
| G16 | S | 配置群反应开关 | 启用及关闭，检查群事件和选中值 |
| G17 | S | 配置群并行模式 | 更改并保存，刷新后核对状态 |
| G18 | S I | 保存并重置反应轮数上限 | group.update 设置合法值、无效值、留空重置，重开群设置核对值与说明。实际到达上限时核对停止原因和提示 |
| G19 | S | 编辑与清除群公告 | 保存正文，再清空保存，核对成员提示词使用新公告 |
| G20 | I | 取消公告编辑 | 改文案后退出，核对保存值不变 |
| G21 | I F | 恢复公告写入失败 | 失败后核对旧公告与编辑草稿仍在，重新保存验证 |
| G22 | PC | 选择和保存群工作目录 | 打开群目录选择器，浏览并保存，核对群详情和重开 |
| G23 | I F | 取消或重试群工作目录保存 | 测试无效或不可访问路径，再选有效目录或取消 |
| G24 | S | 发送群消息由系统选择回复者 | 核对公开时间线、反应链与路由 |
| G25 | S I | 指定成员发言 | 选择具体成员，核对回包和公开发言属于该成员 |
| G26 | S | 取消群反应链 | 对本轮在途链确认取消，核对终态、群主编辑的忙闲保护及后续可用性 |
| G27 | S I F | 群反应链结果提示 | 核对点名、停止原因、失败与恢复，已恢复尝试不得继续显示为整轮失败 |
| G28 | S I | 翻阅群公开历史 | 向上加载更早消息，检查时间线、活动和滚动锚点 |
| G29 | S I | 进入和切换成员视图 | 从头像、卡片或成员标签进入，再切成员和返回 |
| G30 | S I | 读取成员上下文和私有记录 | 核对公开发言、私有行、已保存提示词及只有选定成员的过程 |
| G31 | S I | 外部执行器成员的历史 | 已授权 Codex 和 Antigravity 分开核对，可回看应用实际获知的事件，未知内容不得伪造成原生上下文 |
| G32 | S I F | 成员记录不可读后恢复 | 读取失败与从未请求、旧记录缺口分明，重试只更新目标成员 |
| G33 | S I | 翻阅成员较早记录 | 加载更早记录后切换成员返回，核对各自位置 |

## 查看内容和过程

ToolTurnGroup、ToolCard、ThinkingCard、ReferencePreview、ReferenceHtmlPreview、ImageThumbnail、BrowserScreenshotPanel。tool.detail、reference.preview、attachment.read、generatedImage.read、browser.screenshot。

| ID | 前提 | 操作 | 预期结果与观察点 |
|---|---|---|---|
| V01 | I S | 展开与收起思考和执行过程 | 测试已完成与流式过程，核对计数、工具参数与结果 |
| V02 | I S | 检查命令执行状态和输出 | 覆盖进行中、成功、失败不同退出码以及可折叠详细输出 |
| V03 | I S | 查看文件差异 | 本轮自建文件真实修改，核对修改前后内容、行号、折叠与原件定位 |
| V04 | I | 展开引用的文本和代码文件 | 找有行号链接的引用，核对高亮定位、滚动和回到会话 |
| V05 | I | 打开 HTML 预览 | 使用本轮无害 HTML，显示内容且隔离宿主，失败后仍可返回原消息 |
| V06 | I | 复制引用路径 | 完整路径与原始引用可辨认，不可解析时不伪造路径。只用无敏感测试路径，不复制对话 |
| V07 | I F | 文件预览失败再恢复 | 本轮合法样本引用暂不可用，提示可读，恢复后重试同一引用，不冒充历史原件 |
| V08 | I S | 打开消息附件和生成图片 | 核对原始图片、关闭及缩略图，覆盖原生图与工具结果图 |
| V09 | I S F | 检查附件丢失或读图失败 | 核对可读错误后仍可操作会话 |
| V10 | I S | 看浏览器页面 | 有浏览器工具上下文时打开，核对地址、截图和继续刷新 |
| V11 | I S F | 处理浏览器预览暂无页面或故障 | 检查错误提示及恢复，关闭预览后回到对话 |
| V12 | I | 打开工具和聊天中的外链 | 核对真实浏览器目标及回到原消息 |
## 增补的跨版本与代码入口

以下用例独立于前面 162 项。组件路径以 `web/src` 为根，壳以 `shell/AliasAgent.Desktop` 为根，脚本以仓库根为准。每个操作应指定实际对象，先用同仓 CLI 查询方法，不支持的动作按 I 处理。真实服务只用已授权目标。不能从协议调用成功推断视觉、键盘、生命周期或另一端结果。

### 安装、启动、诊断和版本维护

从 [桌面壳](../../openspec/specs/desktop-shell/spec.md)、[Windows 发布](../../openspec/specs/windows-release-directory/spec.md)、[核心健康监控](../../openspec/specs/core-health-monitoring/spec.md)、[崩溃诊断](../../openspec/specs/crash-diagnostics/spec.md) 和 [发布验收修订](../../openspec/changes/archive/2026-12-25-repair-release-and-acceptance-checks/tasks.md) 回查。构建检查与正式包实际运行分别记。以下 B 项不能作为启动正式版、试验副本、丢失登录或影响用户进程的许可。

| ID | 前提 | 入口、操作 | 预期结果 |
|---|---|---|---|
| D01 | PC | scripts/build_desktop_shell.ps1 原地构建后核验启动路径、Web 静态资源、CLI、工具库、工作进程 | 仅加载本次开发版制品，目录与实际版本一致，开发版名称和绿色图标可辨 |
| D02 | PC | RuntimeProfile、LaunchLayout、CorePortResolver 和 core.ping 核对有效环境、端口与监听归属 | 配置、根、监听和选定 profile 一致，不回退到日常版，不连接其他核心 |
| D03 | B F | CorePortResolver、CoreReadinessProbe 核对端口冲突、非法值、迟到就绪和错误启动身份 | 诊断说明冲突对象，不接错进程，不误关已有实例 |
| D04 | I B | SingleInstance、ShellApplication 的重复打开、启动中唤醒、托盘双击、关闭后恢复 | 同一开发版只呈现一个窗口和一套核心，待激活请求不丢，不与日常版互斥 |
| D05 | PC | DesktopOptions、ShellApplication 与 scripts/desktop_alerts.ps1 启动方读取错误流，正常关闭本轮自启壳 | 正常礼停没有异常弹窗，所属进程和监听释放，无关进程保留 |
| D06 | F B | DesktopAlert、IncidentRecorder、ShellLogger 观察缺失依赖、启动失败、意外退出 | 调用者立即获 desktop.alert 和暂停修复要求，原因、阶段、进程、退出状态可查，不泄漏凭据 |
| D07 | F B | CoreHealthSupervisor、CoreHealthWatchdog 核对短暂延迟、持续无响应、冷却、自动恢复和显式重试 | 单次延迟不误杀，恢复不循环重启，旧通知不改变新核心，失败仍可诊断 |
| D08 | F B | MainForm、WebView2ProcessFailureHandler 核对导航失败、渲染进程退出和重载 | 真实原因可读，重载不重复发送或错误替换会话，核心与页面问题可区分 |
| D09 | F B | JobObject、ShutdownTimeoutEvidence、CoreOutputDrain、MiniDumpWriter 核对高输出、超时关停及崩溃 | 排水不死锁，只处理本组树。现有故障诊断可追溯，不另做数据采集 |
| D10 | B | SelfTestRunner、自检入口、独立核心和 --exit-stdin 的生命周期分别核对 | 自检不创建托盘或宣称 GUI 成功，独立核心不挤占当前实例，退出归属正确 |
| D11 | B | scripts/build_windows_release.ps1、read_windows_native_release.ps1 核对发布版本、重用资源、离线模式和候选清单 | 交付目录不覆盖旧版与开发版，候选和验收文件逐项一致，混入旧制品、缺件或多余解码器被发现 |
| D12 | B | scripts/prepare_desktop_assets.ps1、prepare_desktop_workers.ps1、prepare_video_decoder.ps1、rebuild_sidecar.ps1、sync_sidecar_dll.ps1 | 静态页面、字体图标、工具、运行库、解码器和进程均来自目标制品，不借开发目录或未知系统副本 |
| D13 | B | Windows 版本目录解压、独立运行、CLI 版本配套、相邻版本升级与显式回退兼容性 | 数据和凭据不覆盖，启动冲突明确，旧程序不破坏新历史格式。此处不实际切换、回滚或发布 |
| D14 | N B | android/app/build.gradle.kts、AndroidManifest.xml 核对 APK 版本、应用 ID、安装升级兼容、各构建渠道 | 发行包和诊断变体区分清楚，测试证书不混入正式包，未验安装不得以构建成功替代 |
| D15 | PC F | ConfigurationPageLoad、config.get、core.ping 核对已有根加载、旧配置升级与配置读取异常 | 加载或读取失败不走首次配置，不重置原设置和登录，恢复后显示原群与目录 |
| D16 | PC | workspace.show、workspace.inspect、workspaceEditor.ts 按当前 CLI 支持的 target 和 focus 分项定位，另用不存在的目标 | 定位到指定对象，关闭不串用上一次对象，错误可辨，未知目标不执行任意操作 |
| D17 | B | `scripts/install_windows_release.ps1` 与隔离沙箱 `scripts/test_windows_release_install.ps1` 核对固定单目录 `app\` 原地安装、热备、staging 校验、原子切换与回滚、中文快捷方式、`HKCU\Environment\Path` 与旧构建/备份清理 | 沙箱覆盖 `-WhatIf`、首次安装、原地升级、损坏源包回滚、中文 `.lnk` 不乱码、保留 `REG_EXPAND_SZ` 与非 AliasAgent 条目及 `-PruneBuildOutputs`/`-PruneBackupsKeep`；不触碰开发版 `shell\dist` 与真实日常登录 |

### 管理、编辑、模型和工作区

回查 [创建流程](../../openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/tasks.md)、[日常交互](../../openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/tasks.md)、[整理模板](../../openspec/specs/compaction-templates/spec.md)、[素材库](../../openspec/specs/scenario-prompt-library/spec.md)。

| ID | 前提 | 入口、操作 | 预期结果 |
|---|---|---|---|
| E01 | I | GlobalSettingsMenu、App.tsx 在空、单人、多人群打开设置，外部点击、Escape、窄屏返回 | 管理入口不丢，逐层返回，未保存变更有保护 |
| E02 | S B | Wizard 识别 HTTP、Codex、Antigravity，分别核对无本地命令、无可用模型和已配置三种状态 | 明示可用项和下一步，不探用其他账号、不自动触发登录 |
| E03 | S | ProvidersPage 用已就绪 Antigravity、Codex 检查命令自动发现、显式路径、超时与连接失败 | 不把外部执行器当 HTTP 服务，不因探测失败清空设置，远程界面不显示敏感控制 |
| E04 | S B | CodexAccount、codex.auth.status 核对独立账号状态、缺授权提示、本机与远端差异 | 已有授权保持不变，禁止自动开户、刷新登录或退出。登录开始、取消、注销仅作受限入口记录 |
| E05 | S I | ModelSearch、provider.probe/probeFetch 比较长列表、别名、手填、无匹配、目录刷新和失效项 | 选中身份、来源、上下文窗口、模态及可用档位相符，不以显示名混用同名模型 |
| E06 | S | videoGeneration.setDefault、videoAnalysis.setDefault 分开核对视频生成、画面分析模型及清除默认值 | 生成与理解不互换，委托前说明外发对象与费用，禁用后不再委托 |
| E07 | S I | TemplatesPage 在新建、编辑和派生中换服务与模型，核对冲突选择、取消和重新载入 | 不静默覆盖自订字段，目录缺失可辨，旧项仍能定位，远程配置不回显秘密 |
| E08 | PC | template.patch、template.save 核对工具默认、显式空集、显式关闭和旧模板缺省 | 继承和关闭不同，表单重开与实际成员工具目录一致，不越权扩展 |
| E09 | PC | template.derive 后试改名、与同名冲突、被占用改名和 general 的保护 | 无引用副本改名可读回，引用对象不被破坏，冲突不会写到同名模板 |
| E10 | S | template.save 切换沿用当前模型、专用整理模板、不同一级二级要求，重开 CompactionPreview | 生效目标、要求、分层配置可读，失效引用不静默换模，已完成摘要不重做 |
| E11 | PC | compactionStyle.save 新建、另存、编辑、重命名本轮风格，让两份本轮模板同时引用 | 共享影响范围明确，已关联模板读取一致，副本互不覆盖 |
| E12 | PC I | MemoryStyleEditor 只调整当前模板、改为自定义、撤销及 compactionStyle.delete 删除本轮共享风格 | 本地调整不改其他模板，删除后引用模板保留当时文字，不丢一级二级指令 |
| E13 | PC | command.setGrace 读取默认、预置、自定义及非法值，刷新模板页验证 | 毫秒与秒换算一致，异常值不写入，设置作用范围可辨，不改运行中已执行结果 |
| E14 | I | PromptLibrary 从邀请或建群内新增模板、返回、替换无效模板和取消新建 | 已填成员、名称、公告及草稿不丢，新模板可选，取消不建群 |
| E15 | S | prompt.preview 和 prompt.snapshot 对比素材修订、创建实例、后续模板变更 | 实例保留当时版本与组合顺序，预览不冒充已发送请求，过期能力警告明确 |
| E16 | S I | 旧版斜杠命令的前缀、候选冲突、取消、普通路径 | 现行 Web 未定位相应补全控件，保留旧版差异。普通文本不被吞，命令展开前后能追溯，禁止用其他技能入口代替该项 |
| E17 | I | FolderPickerDialog、workspace.listDirs 核对盘符、绝对路径、空目录、无权目录、上级和改回默认 | 目录展示归属 PC，取消不生效，远程不误用手机路径，显式合法外部路径不因工作区被无故拒绝 |

### 聊天细节、协作与上下文

回查 [群视图](../../openspec/specs/agent-group-chat/spec.md)、[父子群](../../openspec/specs/group-hierarchy/spec.md)、[跨群协作](../../openspec/specs/cross-group-collaboration/spec.md)、[现役派工与旧契约的对应](../../openspec/changes/simplify-group-tools-from-chat-evidence/overlap.md)、[回查与保留](../../openspec/specs/context-source-recall/spec.md)。以下核对用户看到的对应结果，实际调用与权限另按核心及工具清单逐项验证。

| ID | 前提 | 入口、操作 | 预期结果 |
|---|---|---|---|
| C01 | I | sessionTree、SessionList 切换同名根群和多层子群，折叠、重开、重命名及长列表滚动 | 层级、选中、定位均按 ID，隐藏层级不丢数据，菜单不漂移到其他群 |
| C02 | PC | group.create 多成员一次创建，含不同模板、同模板、重名修正、无效模板 | 只产生一个完整群及一个群主，无孤立半成品。继续与重试核对原 clientRequestId |
| C03 | I F | PromptLibrary、GroupEditors 分别在提交前离线和提交后失联，核对 group.create.status 和 group.list | 未发出、结果未知、已成功三态明确，可核对再决定，不重复建群或加人 |
| C04 | I | 邀请编辑器折叠高级项、更换模板、刷新目录和取消，检查建议名称、重名与手动值 | 显示名唯一，手改值受保护，已失效选择不自动换人 |
| C05 | PC | GroupLinks、group.child.create 分别用群主和普通成员创建，内部主持与来源成员主持各测 | 树、主持身份、成员列表、归属群及外部头像一致。名称冲突提供建议，重入不重复建群 |
| C06 | PC | group.parent.set 迁移到其他父群、改回根层、尝试自指或环 | 合法移动后树刷新，非法关系被拒，原群记录、参与权限与工作区不被擅改 |
| C07 | PC | Participants、group.participant.grant 增加来源成员与应用外参与者，分别选读、发言、委托范围 | 显示头像、来源、权限及归属跳转，不算作内部实例，不伪装用户，不泄露来源私有信息 |
| C08 | PC | 仅对本轮参与关系转让、取消转让、撤销与回看历史 | 不合格目标不可接任，撤销后不能新发消息，旧作者身份和记录保留 |
| C09 | S | 群内、子群、外部参与者分别发送和回传，核对原群提醒与对应目标 | 通知只达授权成员，来源可辨，重复回执不多发，无权上下文不展示 |
| C10 | S I | GroupView 单人模板选择、多人自动或点名、取消点名、纯外部主持及忙时追加 | 选项随成员变化，目标移除后不误投，普通回复不展示工作协议 |
| C11 | S | 同时有多名成员工作时观察 GroupView 刷新、状态徽标、头像、占用环、上下滚动与移除 | 名单顺序、行高与操作位置稳定，新到事件不使整列闪烁，移除者只读 |
| C12 | S | GroupReading、group.reading 同一发送分别查看默认和全部，逐个展开收起、切换群再返回 | 默认不播内部日志，展开顺序可追溯，历史工作标记不误隐藏用户原文或成果 |
| C13 | S B | 查看精简入口的服务、模型、发送范围与费用，已获准时核对生成、原文展开和失败回退 | 不擅自外发或重做完成的上下文摘要。交付短版与上下文压缩分开，失效范围不显示旧短版 |
| C14 | S | WorkEvents、GroupProcessRow 按发布、认领、续做、放弃、转交、完成、撤回逐一对照 | 负责人、进展和成果一致，过程按需展开，旧协议记录仍可读，工作状态不冒充新发言 |
| C15 | S F | GroupCorrectionNotice 触发真实暂停后检查 group.step.retry/end、迟到回包和失效操作 | 只操作当前步骤，界面说明影响和下一步，恢复后只有一份最终答复，失败原件仍可查 |
| C16 | I S | chat/sendTracker、SendProgress 核对断线重连、停止请求、切群、过期回包和重新加载 | 每个发送只归原群，不重复投递，进度、已接收、待核对、失败和已恢复清楚 |
| C17 | I | chat/drafts、coreStorage 在多个群切换含文字、换行、图片、视频的草稿，提交同时输入下一条 | 草稿归属正确，旧回包不清空新内容，不能恢复的附件明确提示，切换电脑不串数据 |
| C18 | I S | chat/paging、GroupView、usePrivateHistory 长消息、密集工具和多成员私有事件混合翻页 | 近期对话不被过程条数挤走，边界零重复与遗漏，滚动位置不跳，非底部不强制追尾 |
| C19 | S | ContextSources、context.retention.set/get/list 对同一消息指定成员、重复保留和解除 | 只作用于相关成员，正文不重复，摘要仍可追溯，解除不删除原文 |
| C20 | S | context.source.read 打开一级与二级来源、不同版本、分页、错成员及过期引用 | 正确版本能逐级读原件，越权不泄漏数据，失效不冒充空白或令旧摘要消失 |
| C21 | S | RealContextView 对同一成员查看多轮工具、发言、纠错、失败及压缩辅助请求，再切成员 | 逐次区分真实输入、输出、私有事件与公开结果，不以最后快照或其他成员填缺 |
| C22 | S | 正常重开本轮自启开发版，查 C21 原群并更换模板或改名 | 原请求、全部摘要及引用仍可定位，无重复模型调用。旧缺口显式显示，禁止重建抹平 |
| C23 | S | ContextRing、CompactionPreview 对照容量、预留、原文、各级摘要、工具、系统开销及计量 | 占用归属正确，未计量不显示成零。压缩进行中与已发请求分开，超窗明确报告 |
| C24 | I | ChatMarkdown、Markdown 显示长代码块、表格、引用、行内路径、换行、图片与长链接 | 不执行原文脚本，不改变正文，窄屏可读，折叠和复制控件不遮挡相邻消息 |
| C25 | I | ReferencePreview、workspace/reference 在不同工作目录打开相对、绝对、带空格路径及不同版本的同名文件 | 定位正确行与来源，切换不串旧缓存，当前文件与历史原件区别明确，权限错误可返回 |
| C26 | S | ToolTurnGroup、ToolCard、ThinkingCard 核对并发完成顺序、失败后成功、工具前后正文和空文本回复 | 不吞相邻文字，保留原始结果和思考块，预览长度不影响原件，完整展示尊重权限 |
| C27 | I S | browser/panel、BrowserScreenshotPanel 切换有页面和无页面的群、成员及旧截图 | 不显示其他成员页面，刷新只作用于当前授权目标，关闭后停止无谓更新 |

### 图片、视频、声音和交付

回查 [视频附件](../../openspec/specs/group-video-attachments/spec.md)、[视频生成](../../openspec/specs/agent-video-generation/spec.md)、[音频时间线](../../openspec/specs/group-audio-timeline/spec.md)、[简化交付](../../openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/tasks.md)。使用已获准的本地非敏感素材，所有对外生成均须已有费用与服务授权。

| ID | 前提 | 入口、操作 | 预期结果 |
|---|---|---|---|
| H01 | I | clipboard、chat/attachments 粘贴纯文字、单图、多图、混合内容和不可读图片 | 文字不被误吞，支持的图片按序预览，拒绝项说明原因且保留草稿 |
| H02 | S | attachment.upload/read、GeneratedImage、ImageThumbnail 核对图文混排、无图、读图结果和生成图 | 展示位置、原件和归属一致，查看大图不触发二次生成，未授权成员不见私有媒体 |
| H03 | PC | LocalVideoInput、videoPath 将 MP4 路径接在中文句中，测有无引号、空格、正反斜杠和群工作区外路径 | 识别有效路径并预览，保留用户原文，标点不吞，普通相似字符串不误导入 |
| H04 | PC F | video.upload 走分块、完成、终止和合法无效输入，核对 video.inspect，另核对页面当前 32 MiB 边界 | 成功文件与原样本一致，超限或损坏给出原因，失败不挂入草稿，容量边界按实际版本核查 |
| H05 | I | group.draft.importVideo/attachVideo、videoDraft 对比有效版本、过期草稿、重复附加和移除 | 只影响正确群与当前版本，移除草稿不删除已发消息或共享附件 |
| H06 | S | VideoDraftCapabilities、VideoRecipients 选择原生、连续帧、视觉委托、无能力或多成员混合 | 发送前能判断谁可处理，实际外发与授权一致，工具不可用不误判整轮失败 |
| H07 | PC I | VideoPlayer、workspace.show 的视频目标分别打开、播放、暂停、定位、关闭、重读和切换 | 封面时长与原件对应，音轨有无可辨，错误不锁死聊天，旧播放状态不串新视频 |
| H08 | S | videoProgress、VideoGenerationJobs、videoGeneration.list/get 查看创建、处理中、成功、失败和多任务 | 聊天只显示一次进展与附件，无重复常驻状态栏，详情和任务 ID 对应 |
| H09 | S F | videoGeneration.cancel/resume 在可取消、取消未决、失败恢复、重进应用等情形读回 | 状态真实，恢复只查询或取回原结果，不重复扣费，已完成附件仍可核对 |
| H10 | PC I | audio.import、audio.inspect 对音频、含音轨视频、无声视频、多轨和不支持格式看附件 | 文件名、时长、类型和错误可辨，聊天不自动弹出分析、音符、剪辑面板 |
| H11 | I | AudioReply 试听单个和成对时间引用，原消息翻出当前页，另核对过界、缺轨及无权引用 | 从所属消息回听对应区间，关闭即停止，无效段有提示，不能自动播放其他群内容 |
| H12 | PC I | MusicPanel 的指定片段、两遍循环、A/B 切换、音量匹配、关闭与取消 | 起止、切换位置与选择一致，旧音频不继续响，后台结果不覆盖新选择 |
| H13 | PC I | NotesPanel、Video 的乐谱入口核对音符、轨道、MIDI 版本，已有成果加入草稿 | 所选版本和目标群正确，原曲保留，取谱失败不改变草稿 |
| H14 | PC I | MixPanel、audio.versions、audio.preview 比较混音版本，试听、关闭、选择交付版本 | 渲染后能辨认选中版本，旧结果可回查，试听不覆盖原件也不自动发送 |
| H15 | I | AudioDownload、audio.export 分别核对 WAV 和 MIDI 文件名、格式、字节、失败重试 | 下载与已选成果相同，重复查看不重新制作，取消或失败不冒充成功 |

### 远程、手机浏览器和 Android 增量

回查 [远程访问](../../openspec/specs/mobile-remote-access/spec.md)、[手机 Web](../../openspec/specs/mobile-web-chat/spec.md)、[隧道恢复](../../openspec/changes/archive/2026-12-19-stabilize-mobile-tunnel-recovery/tasks.md)。N 只记录已实际可用的端，不假设能操作设备、变更隧道或配对。缺少可用端时这些行仅表示未验范围。

| ID | 前提 | 入口、操作 | 预期结果 |
|---|---|---|---|
| U01 | N | mobile status/probe 与 MobileAccess 面板分别核对关闭、启用、启动中、故障与恢复 | 入口状态、电脑名称、地址、设备和建议动作一致，未验证地址不宣称可达 |
| U02 | N I | 入口管理中核对域名地区组合、路径自动发现、配置过期和未保存冲突 | 可选择保留草稿或采用最新值，危险变更明确影响，不暗中切换入口 |
| U03 | N F | 观察现存隧道临时断线、存活但不可达、恢复、确认地址变更和客户端退出 | 短暂中断优先原地恢复，区分新地址和同址恢复，不生成多条隧道，最近异常与恢复时间可查 |
| U04 | N F | 对既有授权端核对心跳、空闲、前后台、断线、重连和重新同步 | 离线操作可辨，网络中断不清登录，恢复不漏最新消息、重复发言或重复加人 |
| U05 | N B | 对照浏览器与 Android 的授权失效、过期邀请、异环境及已有有效配对 | 失效不泄漏受保护资源，普通离线不误导重新配对，不操作现有设备授权 |
| U06 | N | 远程设置对照 PC 的服务、模板、群成员、来源、子群、工具详情和媒体 | 允许的操作与同一电脑同步，密钥脱敏，桌面本机认证及诊断不向远端开放 |
| U07 | N I | phoneNavigation、ChatShell 对照列表、群聊、详情、成员、模板、邀请、返回与键盘高度 | 每次返回只退出最上层，草稿、滚动位置和选中对象保留，底部操作可达 |
| U08 | N I | 换电脑入口、兼容旧页面的顶栏、按系统返回及从错误页恢复 | 入口不重复，失败仍可回原电脑，已持久化的目标只有授权就绪后才变更 |
| U09 | N I | MainActivity 处理系统图片选择、取消、重复选择、旋转及页面销毁后的迟到结果 | 只有当前页面获得图片，原草稿不受旧回调污染，选择器不挂起 |
| U10 | N I | WebChromeClient 的提示、确认、取消和返回，再检查外部地址交接 | 对话框只影响当前页面，取消无副作用，外链不替换已授权应用页 |
| U11 | N F | MainActivity、PairingAddress 对比离线、超时、无效目标、证书异常、页面尚未就绪与授权拒绝 | 分别显示可理解的恢复方向，不把无效页面记成已连接电脑，错误回调不覆盖新页面 |
| U12 | N I | 比较弱网翻页、展开历史详情、附件加载、前后台切换与 Android 恢复 | 按需读取且权限一致，未加载不冒充缺失，页面返回后仍能定位原消息 |

## 使用边界和维护

- 本页可直接按 ID 排程。上述每一行的合法入口、操作、终态和限制均是独立核对项。与工具、核心清单交叉时，可引用同一次操作定位，分别核对真实调用和可见终态，不能只认方法返回成功。
- 功能改动同时更新对应 ID、前提和判据，新增入口新增编号。已替换的行为保留编号及替代关系，旧版限定路径标明适用版本。原始历史定义仅作溯源，不从历史任务恢复隔离核心、脚本代答、人工鼠标、导出或清理行为。
- 入口依据还包括 [桌面指南](../user-guide/desktop-shell.md)、[Web 管理](../user-guide/web-management.md)、[手机连接](../user-guide/mobile-web.md)、[Android 客户端](../user-guide/android-client.md)、[界面定位目标](../../web/src/workspaceEditor.ts)、[CLI 语法](../../rust/core-host/src/bin/aliasagent/usage.txt) 和 [主界面路由](../../web/src/App.tsx)。原指南与现行规格冲突时将差异交主审，不能自行降低要求。

## 阶段 O1：卡片网格与气泡框

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| UI-O1-01 | dev 版已启动，场景内至少有 1 张角色卡与 1 条片段 | `workspace.show {"target":"promptLibrary"}` | 实窗打开场景素材库，搜索结果按响应式卡片网格展示（类型胶囊/名称/`vN`/摘要/标签胶囊 + 「查看」）；`workspace.inspect` 回 `matched: true` | 卡片重叠、裸色或任意值样式、标签胶囊做成按钮、`matched: false` | 实窗截屏 + `workspace.report` |
| UI-O1-02 | 已存在带共享片段与工作区规则的群 | `workspace.show {"target":"groupSettings","id":"<gid>"}`；再对已归档群重复一次 | 抽屉内直接可见「群共享片段」气泡区（`#1`/`#2` 可调序/移除）与「自动加载工作区规则」开关；归档后两者均 `disabled` | 归档群下仍可写；保存不走 `group.update` 或省略/清空语义不对 | 实窗截屏 + `group.view` 读回 `sharedFragments`/`loadWorkspaceInstructions` |
| UI-O1-03 | 已存在群与成员，成员至少一次请求 | `workspace.show {"target":"group","id":"<gid>"}` 后点成员页签 | 默认可见「已加载规则来源（L0–L4）」：自动文件层虚线气泡 + 状态徽章，群共享/成员层实线气泡（序号、`vN`、name）；摘要无正文 | 徽章缺失、出现正文、错层或气泡不可见 | 实窗截屏 + `group.view.promptLayers` |

## 阶段 O2：运行中进度与本机跳过

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| UI-O2-01 | 唯一开发版打开含运行中成员步的群（并发群同时两名成员在跑）；再在配对移动端打开同一群 | 观察原问题的「查看过程」主行；点「跳过该成员」；再分别在无工具调用的纯文本重试（`correctionsUsed = 2`、耗时 ≥ 10s）与配对移动端重复一次 | 无工具调用时过程行也挂载，主行实时显示「自动纠正第 2 次 · 已耗时 Xs」；展开/收起与「跳过该成员」是外层容器的兄弟按钮（无嵌套 `<button>`）；点击后仅发一次 `group.step.skip` 且按钮防重入禁用；展开详情按并发成员逐行列出请求数、纠正数、耗时、脱敏原因与各自跳过入口；无 `clientSendId`/跨页活跃步有可见兑底状态条；配对移动端不渲染跳过按钮；空闲/卸载后不再留定时器 | 无工具调用时不挂载过程行；按钮嵌套 `<button>`；重复点击发多次 RPC；移动端出现按钮或 `canSkip = false` 仍可点；常驻定时器；样式违反 `tokens.test.ts`（裸色/任意值/非法间距） | 同根实窗截屏 + `workspace.report`/`workspace.inspect` + Web Vitest（`GroupProcessRow`/`GroupView`/`tokens`） |
| UI-O2-02 | 唯一开发版内一个成员步被本机 `group.step.skip` 跳过（该步带 `correctionsUsed > 0`） | 在默认聊天视图与成员视图查看终态；再刷新页面/重进群 | 过程行与默认聊天视图均清楚显示「<成员名> · 已由用户跳过」；不弹故障框或模态框，不显示「自动纠正已暂停」或重试/结束按钮，不暴露内部协议码 | 默认聊天视图仍被过滤掉而看不到；带 `correctionsUsed` 时误报故障/纠正暂停；弹窗阻断；显示 `user_skipped` 等内部代号 | 同根实窗截屏 + `group.chain`/`group.task.get` 终态 + Web Vitest（`GroupCorrectionNotice`/`GroupView`） |
| UI-O2-08 | B/B1 活跃，延迟 `group.chain` 回包 | 请求中重复 B1 或增加 B1 计数，再回更晚的 B2，反向先送 B2 再回 B1。普通和混合快照均按本地纠正次数、请求中事件、快照顺序送入 2→1→3、2→3→4、2→3→1，测试空快照、失败回包、等时重试、终态及切群重连 | 展开只见 B/B2，跳过载荷精确命中群、B 和 B2。三组纠正数分别为 3、4、3，请求数分别为 4、5、4。混合快照接收有效增量，空快照只保护请求期间真正推进的步。错误提示可见，重复迟到不复活旧步 | 旧尝试遮挡新尝试、计数停滞或倒退、误删或跨群残留、跳过目标错误 | `web/src/App.runningSteps.test.tsx` 的延迟回包、混合与空快照、切群重连和等时重试用例 |
| UI-O2-09 | 两条历史过程行和一条可跳过的活跃行 | 拒绝跳过请求，切换到跨页状态条重试，再让新尝试失败并结束 | 仅失败尝试显示一个提示，重试可用，历史行无提示，终态清除 | 重复 alert、跨尝试残留或重试仍禁用 | `web/src/group/GroupView.test.tsx` 的「跳过失败只在对应尝试提示一次」 |

## 阶段 P1：并发群空闲群主与外部工具桥同轮刷新

入口为 [模板页](../../web/src/components/TemplatesPage.tsx)、[工具库组件](../../web/src/components/TemplateToolLibrary.tsx)、[组件回归](../../web/src/components/TemplatesPage.test.tsx)、[群聊界面](../user-guide/group-chat.md) 与 [外部指南](../user-guide/external-harness-agent.md)。截图只验界面，对话过程一律用原群真实上下文核对。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| UI-P1-01 | 唯一开发版已开模板配置页，存在可用执行目标（含本地 Codex / Antigravity）；另备一份已保存模板与一份带显式工具集（含空集）的派生模板 | （a 新建）点「添加模板」后依次选 gateway、本地 Codex / Antigravity 或已登记外部 provider，不手动调整工具；（b 手动选择）在（a）中手动勾选或取消至少一项后再切换目标；（c 已有模板）打开已保存/派生模板并切换目标。各例只核对勾选状态、文案与保存 payload，不覆盖已有模板 | （a）新建且未手动调整时，切换目标按目标 `recommendedTools` 刷新（外部目标默认勾选 `read_file`/`write_file`/`edit_file`/`run_command` 等可用工具，与 `template.list` 一致）；文案说明勾选工具经 MCP 桥提供给外部运行时、可按需勾选或取消、群聊在只读沙箱运行且认领工作后才能经工具桥修改文件与执行命令、自带工具由外部运行时提供；（b）手动选择后保留手动集合，不被目标推荐覆盖；（c）已有模板保留自己的显式 `tools`（含 `[]` 空集），不自动套用推荐（推荐仅用于新建且未手动调整的情形）；取消后保存以用户选择为准 | （a）外部目标默认漏勾基础编码工具，或新建未手改时切换目标不刷新推荐；文案退回旧口径（如「群聊受群工作授权约束」）或声称全部工具都需先认领；（b）手动选择被推荐覆盖；（c）已有模板的显式工具（含空集）被改写为推荐。本项**不**要求界面逐字展示「默认读取与搜索免认领」：该口径以用户指南与 `group.work.policy` 为准 | 同根非交互截图 + `workspace.inspect` + `template.list` 回包；组件回归 `TemplatesPage.test.tsx` 的 `keeps recommendations until manual selection and keeps selections on directory refresh`、`explains the read-only group sandbox and bridge authorization for external targets`、`opens saved and derived templates with their explicit tools and saves an explicit empty array` |
| UI-P1-02 | 唯一开发版内 `parallelEnabled = true`、`reactionsEnabled = true` 的真实网关多人群，成员「乙」正在后台执行 | 发送不带 `@群主` 的新消息，观察同一真实窗口里的群主回复与仍在途成员行；展开「查看过程」后刷新重进群一次 | 旧成员行仍显示运行中，同时出现空闲群主的新回复或新派工；刷新后两边状态一致，不把旧成员误报为完成或失败 | 窗口内只有旧成员、需手写 `@群主` 才出现新回复；旧成员行被插断、清空或误报终态 | 同根非交互实窗截图 + 原群 `group.view`、`group.chain`、`group.task.get` 交叉核对（前端提示不作过程证据） |
| UI-P1-03 | 唯一开发版已开模板配置页，且本机存在可用 `@local/codex`（或已登记外部 provider）；另备一份已保存模板与一份未保存编辑的草稿 | 用纯 CLI 发送 `workspace.show { "target": "templateEditor", "action": "create", "provider": "@local/codex", "focus": "toolSearch" }`，再发送 `workspace.inspect { "target": "templateEditor", "action": "create" }`；另用不可用 `provider`、带 `id`/`modelId`、`inspect` 带 `provider` 分别试探；在已有脏草稿（新建/已有模板）与派生表单上重发；另在场景素材库输入未保存场景名或素材正文、保持写入进行中时发新建模板请求；另只输入标签而不点「添加标签」后分别取消草稿与直接保存成功（应恢复导航）、保存失败（应保留正文和标签并继续阻止离开）；并在建群页改群主显示名后点「新增模板」（含嵌套表单干净与写入子草稿两种）再发新建模板请求 | 窗口打开新建模板表单（非派生），执行方式预选 `@local/codex`、工具区默认勾选与 `template.list` 推荐一致，`toolSearch` 展开并聚焦，`workspace.inspect` 返回 `matched:true, dirty:false, focused:"toolSearch"` 且不保存任何草稿；不可用/非法 `provider` 由核心拒绝且界面绝不静默回退到其他执行方式；脏草稿不被覆盖（同一新建表单仅聚焦）；派生表单不被 `action="create"` 误命中；素材库有未保存内容或操作进行中时不被关闭或卸载（干净素材库仍可被替换）；仅输入未添加的标签后取消或保存成功，素材库恢复 `dirty:false, pending:false` 且新建模板与建群恢复放行，保存失败时保留正文与标签并继续拦截；建群页内嵌新建模板不切换面板，父草稿与子草稿均保留，父级脏草稿时新建模板被阻断 | 新建表单未打开或 `workspace.inspect` 不匹配；选中执行方式或已选工具与 `template.list` 不符；`toolSearch` 未展开/未聚焦；不可用 `provider` 静默回退到首个执行方式；脏草稿被重置或派生表单被误判；素材库草稿或进行中操作被中断；取消或保存成功后素材库仍报脏并误拦新建模板/建群，或保存失败时丢失正文与标签；建群父草稿或嵌套模板子草稿丢失，或嵌套表单被误判为独立 create 目标；产生 `template.save`/`template.derive` 写入 | 同根非交互实窗截图 + `workspace.inspect` 回包 + `template.list`（`includeLocalCodex:true`）；协议回归 `workspace.rs::template_create_accepts_only_desktop_show_and_inspect_parameters`（create 白名单、拒绝 `id`/`modelId`/非 create 带 `provider`/`inspect` 带 `provider`/移动端）、`template_create_local_provider_needs_detection_or_reference`（已配置 provider `kind` 与本机 `@local/codex`/`@local/antigravity` 检测或已有模板引用）、`bin/aliasagent/tests.rs::workspace_editor_catalog`；组件与实际导航守卫回归 `TemplatesPage.test.tsx` 的「纯 CLI 新建模板入口（阶段 P1）」全组（含「素材库有新场景名、素材正文或进行中操作时新建入口不关闭也不卸载素材库」、「建群等流程内嵌的新建模板不算独立 create 目标且阻断外部导航」）、`PromptLibrary.test.tsx` 的「输入标签后取消草稿清掉残留输入，素材库恢复可被新建模板与建群导航」、「输入标签后直接保存素材：标签随保存提交，保存成功后恢复可被新建模板与建群导航」、「保存素材失败时保留正文与标签并继续阻止离开」、`App.workspace.test.tsx` 的「workspace.show templateEditor create 不卸载带未保存内容的素材库，干净素材库仍可被替换为新建表单」与「素材库仅输入未添加的标签后取消草稿即恢复新建模板与建群导航，保存失败则保留正文标签并继续拦截」与「建群页内嵌新增模板时 CLI 新建模板不换页卸载，父草稿与子草稿都保留；父级草稿也不被覆盖」、`workspaceEditor.test.ts` 的「嵌套新建模板与带未保存内容或进行中操作的素材库阻断外部导航，干净时放行」、`protocol.test.ts` 的 `workspace.show dispatches only valid opt-in notifications without consuming RPC replies` |

## 阶段 P2：同伴协作备注与工作续做

入口为 [模板页](../../web/src/components/TemplatesPage.tsx)、[管理纯逻辑](../../web/src/manage/logic.ts)、[群成员编辑面板](../../web/src/group/GroupView.tsx)、[添加成员弹窗](../../web/src/group/GroupEditors.tsx)、[成员面板字段清单](../../web/src/group/cards.ts)、[模板页回归](../../web/src/components/TemplatesPage.test.tsx)、[群聊回归](../../web/src/group/GroupView.test.tsx) 与 [模板指南](../user-guide/agent-templates.md)。截图只验界面，对话过程一律用原群真实上下文核对。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| UI-P2-01 | 唯一开发版打开模板配置页，存在已配置 `peer_notes` 的模板；另备有协作历史与零历史的两份模板 | 编辑该模板，核对主表单区域（不在「高级设置」折叠内）系统提示词下方的「同伴协作备注（仅同群其他成员可见）」输入框与「基于协作记录生成草稿」按钮首屏可见；点草稿按钮；手改后保存；再分别打开「添加模板」与点「派生」；并在草稿未返回时先切到另一份模板或手改备注 | 输入框回填已保存备注；草稿只填入输入框并标为未保存（`data-dirty=true`）、不自动调 `template.save`，零样本时只显示核心提示且保留已填内容；请求期间换表单（切换/取消重开/派生）或手改备注时，该响应连同提示与忙碌态整个丢弃，不动新表单；保存时向 `template.save` 提交去首尾空白后的 `peerNotes`（空串清除）；新建与派生表单的备注框均为空，派生不继承源备注 | 控件藏在「高级设置」折叠内或首屏不可见；点草稿直接保存或覆盖用户已填内容；旧表单的草稿/错误提示写到新表单或卡住忙碌态；派生/新建带出源备注；清空保存仍保留旧值 | 同根非交互实窗截图 + `workspace.inspect` + `template.list` 回包；组件回归 `TemplatesPage.test.tsx` 的「主表单紧邻系统提示词提供备注与草稿按钮，编辑回填、去空白保存并支持清空」「新建与派生都不继承源模板的同伴备注，草稿按钮在未保存前禁用」「草稿按钮只回填并标为未保存，零样本保留已填内容且提示原因」「过期草稿响应不改动新表单、提示或忙碌态，也不自动保存」与 `logic.test.ts` 的「同伴备注去空白提交，空白串显式清空」 |
| UI-P2-02 | 唯一开发版多人群，成员「甲」已配置群内覆盖备注（或只有模板备注）；同群至少另一成员存在 | 点甲的齿轮打开成员设置面板，核对「同伴协作备注覆盖（仅同群其他成员可见）」初值；填写后保存；清空后保存；另在添加成员弹窗的「配置群内同伴协作备注（可选）」填入后加入 | 初值回填 `overrides.peerNotes`；保存调 `group.member.update` 并提交 `overrides.peerNotes`（整层替换时同时保留工具子集/提示词追加/思考强度）；清空保存提交空串，`group.list` 的 `overrides` 不残留空键并回退模板值；添加成员弹窗留空时不提交该键 | 保存写丢其它覆盖项；清空后残留空键；添加成员弹窗变必填或总发空键；面板文案暗示本人可见自己的备注 | 同根非交互实窗截图 + `group.list` 回包；组件回归 `GroupView.test.tsx` 的「成员面板可填写与清除群内同伴协作备注覆盖」「添加成员可选用群内同伴备注覆盖，留空不提交该键」与 `cards.test.ts` 的八项面板字段清单 |

## 阶段 Q2：后台作业可见性与单作业停止

入口为 [协议与解析](../../web/src/protocol.ts)、[作业合并与协调](../../web/src/group/activity.ts)、[应用级事件与快照协调](../../web/src/App.tsx)、[过程行与兜底条](../../web/src/group/GroupProcessRow.tsx) 与 [群视图](../../web/src/group/GroupView.tsx)。截图只验界面，对话过程一律用原群真实上下文核对。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| UI-Q2-01 | 唯一开发版可见窗口停在并发双成员群（成员 A 已转入后台长静默命令、成员 B 并行另一任务）；另备配对移动端视图 | 在折叠态与展开态分别观察原提问的过程行；点一次「停止命令」，在按钮已禁用后再点一次；再在配对移动端打开同一群 | 折叠与展开态都直接展示在途后台作业的成员、作业类型、已耗时与已静默时长（即使当时无运行中成员步）；首屏出现仅本机的「停止命令」，点击只发一次 `group.job.kill` 并立即禁用/重入不重发，终止后作业行消失；配对移动端不渲染「停止命令」按钮，但能看到耗时与静默时长 | 折叠态看不到后台作业；重复点击发多次 RPC；移动端出现按钮；样式违反 `tokens.test.ts`（裸色/任意值/非法间距）；终态后作业行不消失或迟到事件使其复活 | 同根非交互实窗截屏（默认/折叠视图与终态清除态）+ `group.chain`/`group.task.get` 回包 + Web Vitest（`GroupProcessRow`/`GroupView`/`tokens`） |
| UI-Q2-02 | 唯一开发版多人群（同一发送有多个在途后台作业，或一个当前页、一个已离开当前页的后台作业）；另备老核心（`group.chain` 不返回 `backgroundJobs`） | 让用户消息离开当前页观察过程行卸载与兜底状态条接管；制造一次 `group.job.kill` 拒绝再重试，并让另一个本机入口受理另一个作业的终止（`canKill` 变 false）；对照老核心响应核对既有文案 | 跨页两入口（过程行与兜底条）共享同一份按 `jobId` 防重入（卸载后仍禁用，全程只发一次）；同一作业不被过程行与兜底条重复展示；序号更高的快照立即生效，同序号快照只允许撤销 `canKill`（按钮消失，其余字段不倒退），同序或更旧的迟到包不能恢复按钮；停止失败只在对应作业提示一次，作业消失后提示自动清除；`backgroundJobs` 为空时界面文案与既有版本一字不差 | 跨页重复发送 `group.job.kill`；同一作业重复展示；请求期间推进后丢弃序号更高的快照；同序或旧包恢复已撤销的停止按钮；失败提示常驻或误报到其他作业；空作业时多出文案或元素；把老核心缺字段当成无作业而抹掉本地在途作业 | 同根非交互实窗截屏 + `group.chain`/`group.task.get` 回包 + Web Vitest（`App.runningSteps.test.tsx`、`GroupView.test.tsx`、`GroupProcessRow.test.tsx`、`protocol.test.ts`） |
| UI-S-01 | 唯一开发版可见窗口，已登记外部调用者（在线/离线/已撤销），打开 1 对 1 外部直聊房与普通多人群（含 `can_read` 与仅 `can_send` 外部参与者） | 在侧栏「外部 Agent 直聊」一键打开直聊房；启动/退出 `participant listen` 观察 `caller.presence` 实时切换绿/灰在线点；在直聊房选择图片与通用文件并发送；在普通多人群输入 `@` 呼出候选弹层；验证桌面壳 `external_message` 气泡策略 | 直聊房零内部成员正常渲染，隐藏「成员视图」标签、缺群主提示、`group-empty-members`、右栏与 `VideoPicker`；实时随 `caller.presence` 切换绿（`bg-ok`）/灰（`bg-muted`）在线点，离线显轻量提示、撤销显只读横幅并禁发；直聊房附件上传走 `allowAnyFile:true` 并在时间线渲染图片缩略图与通用文件芯片；普通群保留 `speaker-select`，`@` 候选弹层纳入 `can_read` 外部参与者并排除无 `read` 权限者；桌面壳对非前台同群 `external_message` 弹无正文右下角气泡且点击直达目标房，零 `desktop.alert` | 直聊房显示缺群主/空成员占位或阻断发送；在线点不随 `caller.presence` 刷新或使用裸色违背 `tokens.test.ts`；普通群丢失 `speaker-select` 或 `@` 弹层混入无 `read` 权限者；桌面气泡泄露消息正文或触发 `desktop.alert` | 同根非交互实窗截屏 + Web Vitest（`directExternal.test.tsx`、`tokens.test.ts`）+ Shell 单测（`ExternalMessageNoticeParsesDeduplicatesSuppressesActiveRoomAndRoutesClick`） |

注意事项：Web 只能展示无正文元数据（`jobId`/`kind`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/`lastOutputAt`/`silentMs`/`stdoutBytes`/`stderrBytes`/`progressSeq`/`canKill`），绝不展示命令文本、参数、路径或输出正文；移动端一律不渲染「停止命令」按钮，核心也会对所有移动端回报强制 `canKill = false`。
