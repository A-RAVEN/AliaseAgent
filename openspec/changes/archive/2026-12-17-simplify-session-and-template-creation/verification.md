# 建群与模板交互验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> **2026-12-17 复审更正。** 保留已验证的建群写回及预检。重连写入保护、默认视图和调用方全程接收告警待补（G1、D1、F2）。见[统一修复与验收](../2026-12-19-resolve-archive-review-findings/acceptance.md)。以下为原始记录。

2026-12-16 至 17 日。基线 `6424e9d`。本轮开始时没有本变更、构建、数据根和操作标识相同的验收记录。旧版单聊、空群创建与旧树截图不计入本轮。

## 真实应用

[构建与进程](evidence/builds.json) · [CLI 请求和读回](evidence/cli.json) · [手机读回、导航和截图散列](evidence/android.jsonl)

两端使用同一隔离根 `%TEMP%/aliasagent-uxcreation/aliasagent-test-work`。测试服务 review 使用本机占位地址，未调用真实模型。只用 AliasAgent CLI 操作产品。Windows 通过 capture_windows_release_window.ps1 校验可见窗口和程序路径，再用 PrintWindow 采集。Android 复用测试设备的配对，使用 android_paired_acceptance.mjs 的只读回执路径，核对前台 APK 后采集。新建群不造对话回执，直接比对群 ID、群名、群主和全部有效成员 ID。

| 场景 | CLI 可核对的结果 | Windows | Android |
| --- | --- | --- | --- |
| 一位群主直接开聊 | solo 的群名为项目经理，唯一成员为群主 | [单人](evidence/pc-solo.png) | [单人](evidence/android-solo.png) |
| 多人建群、改名与邀请 | team 一次创建三人，reconcile 原标识核对未新增记录，invite 后群有四人。评审仅有 read_file，测试的工具子集为空，轮数为 51 | [群详情](evidence/pc-team.png) · [成员](evidence/pc-reviewer.png) | [四人群](evidence/android-team.png) |
| 树与外部群主 | sub 的上级为移动端改版。roster 共三个群，设计复核是子群 | [子群](evidence/pc-child.png) | [列表](evidence/android-tree.png) |
| 模板、服务、风格和角色 | 项目经理使用项目交接，派生程序员后清除风格并显式清空工具，来源保持不变。引用模板拒删并列出三群。roleSceneRead 核对角色摘要、标签、能力。模板预览版本相同 | [风格预览](evidence/pc-style.png) | [风格预览](evidence/android-style.png) |

桌面壳 10288、核心 4988、worker 44576，端口 18946。桌面退出 0 后启动配对验收。首次配对预检发现本机 ADB 服务尚未启动，未启动应用。仅补启 ADB 43708 后进入配对检查。模拟器 40728，APK 1827，沿用 1.6.0-rc.7 测试宿主及 CLI，使用本次单独编译的 mobile-fixture worker 和 paired-acceptance Web。测试构建可转发本地 CLI 定位，生产移动端未增加管理权限。配对脚本清理确认通过，另关闭本次 ADB，核对 5037、5558、5559、55224、19445、19466、18946 都已释放。

起初用户正式版 39792 和开发版 7872 同时在运行。按用户授权分别通过 CLI 停止核心，核对退出后结束两个旧壳。验收后只恢复原正式版 1.7.0，壳 47144，窗口可见，daily 端口 16705 与 core.ping 正常。未覆盖用户的程序或数据。

## 启动故障及回归

1. 23:59:03 核心 44792 已绑定 18946，读取 build/dev-native/current.txt 失败，退出 1。仅补组件后，00:00:00 核心 19640 启动 worker 13404，worker 报 `web root outside program directory`，退出 1。失败的壳 19028、20380 已清理。原始日志在隔离根 logs/desktop-shell.log 和本地构建 evidence/failed-*.log。
2. 首次手动补文件只用于定位。修复落在 build_desktop_shell.ps1 调用的 prepare_desktop_assets.ps1、sync_sidecar_dll.ps1 和 LaunchLayout。以[原始外链](evidence/before-layout.json)和缺失指针为输入，构建代码按当前版本复制并验证三个 DLL，生成程序内的 Web 实体目录，不更改外部输入。相同测试根、18946 和启动参数通过，[实际进程与模块路径](evidence/startup-proof.json)和[恢复后的窗口](evidence/pc-recovered.png)对应壳 46932，退出 0。另用 test_desktop_assets.ps1 自动构造组合条件后跑完整桌面壳构建。正式包独立验证自身清单，已安装 1.7.0 共 534 个文件通过，未使用开发版组件指针。
3. 启动预检、启动失败、运行期警告和错误发出 desktop.alert。启动方在界面提示前收到可读事件，含暂停标记和优先修复指令。桌面壳测试覆盖 32 项，新增通知断言后单独核对两条事件路径。测试读取仍在写入的日志曾有共享冲突，改为允许并发读写后该项通过。[真实调用方捕获](evidence/alert-live.json)使用故意不存在的仓库标记，进程 42636，调用方中断，退出 2，未弹出模态窗口。旧 1.7.0 不含新增事件。

## 独立回归与范围

- Rust 使用 cargo check、隔离目标目录构建和六项定向测试，覆盖事务与重放、轮数边界、标题与成员推理、升级、备份及回退。旧迁移用例把版本写死为 28，改为比较数据库当前版本并检查列后，该项通过。另有两项 CLI 离线合同测试，覆盖方法目录与旧核心能力检查。
- Web 使用 Vitest 定向覆盖群模型、聊天发送、名单核对、列表、草稿、模板、服务和提示词。修正旧界面断言和错误回复模拟后，针对失败项验证通过。手机逐层返回、错误聚焦和断线后不自动补发均有组件证据。截图后又调整了空群聊提示和同名模板显示，补充组件测试、TypeScript 检查及生产构建通过。截图保留改文案前的现场。
- 构建输出和本机回执位于 `build/simplify-session-and-template-creation/evidence`，组件与协议日志位于 `%TEMP%/aliasux-*.txt`。未将组件截图、协议或往期结果计作本轮 GUI 验收。

## 建群场景

以下场景替换[原验收清单](../2026-12-19-add-android-mobile-client/gui-parity.md)中的单聊与空群创建操作。真实应用的资源和截图沿用上表。组件、协议与 Rust 断言单独列出。

| 编号 | 新场景 | 结果与来源 |
| --- | --- | --- |
| S01 | 用一个模板开聊 | CLI 的 solo 群只有一个成员，群名、群主及两端界面见单人行。 |
| S02 | 首轮前编辑共用、专属和追加说明 | PromptLibrary 组件断言三段分别进入群、群主、实例覆盖，team 的成员权限另由 CLI 读回。 |
| S03 | 预览组合提示词 | 组件验证预览不建群，提示缺少能力且不改工具。 |
| S04 | 加入同伴、填写说明后取消 | 组件确认关闭一次，未请求 group.create，也未调用创建回调。 |
| S05 | 提交后丢失回执 | 组件核对原参数，CLI 的 reconcile 核对原群 ID 和记录数量。 |
| G01 | 为历史无群主群补设群主 | Rust 用隔离旧数据拒绝无效群主，设为已有成员后重开，标题、成员与回执保留。GroupView 组件验证补设前禁止发送，补设后保留原草稿。 |
| G02 | 一次创建多人群再邀请 | CLI 的 team 和 invite 分别读回三人、四人，群主、名称和权限见多人行。 |

## 加人断线

- 协议测试用本机 WebSocket 对端。未连接或传输层同步拒发时写入零次。服务端收到邀请后断开，重连一次，除心跳外只见一次 group.member.add 和一次 group.list。测试监听 59851、61970、61972 已释放。
- GroupView 组件覆盖原群草稿、同名不同模板、查无成员、读失败、旧连接迟到名单和切群。核对到已有成员不补发，查无成员后需手动提交。协议测试与组件测试都没有经过 cpolar。

## 截图后的增量验证

- 实际发送跟踪器收到核心确认才清除本次点名。失败保留，迟到确认不覆盖新选择或新草稿。窄屏编辑器按可见视口布局，保存和取消位于表单滚动区外，组件模拟视口收缩及恢复。
- 桌面壳通知补充“修复并验证通过后，立即从中断点继续原任务，无需用户再次确认”。Release 单元测试直接解析输出的 JSON 验证指令。上文真实进程回执早于这次补充。已安装 1.7.0 未替换。
- 最终 Web 通过 TypeScript 检查和生产构建，有大于 500 kB 的分块提示。产物在 build/simplify-session-and-template-creation/web-invite，index.html 的 SHA-256 为 `8749EED8BD3FB45762B35FDEF403D657B58127727CCDF9D6B518BEB89F2F74F9`。本次增量不沿用前一构建的截图作为验收结果。
- 本机日志在 `%TEMP%/aliasux-*.txt`。对应后缀为 legacy-owner、draft-cancel、joins、mentions、write-boundary、resume-alert、invite-build。joins 中一次测试误用普通回调做调用次数断言，改用可观察的回调后该项在 mentions 中通过。

## 编辑器 CLI 增量

- 本机编译了 Rust 核心和 CLI。用脚本入口检查方法目录。核心、CLI 三项定向测试核对参数、单窗口投递、回执归属、敏感字段拒绝、超时、断线、移动权限和目录。mobile-fixture 单独通过 cargo check。
- Web 六项测试覆盖旧导航和四个新目标、字段聚焦、保留修改、输入框与邀请弹窗的前后台关系、应用登记与读回、视口和滚动区裁切。协议测试的回环端口 57126 已释放。App 测试使用内存连接，未启动应用。
- TypeScript 和生产构建通过，仍有大于 500 kB 分块提示。产物 build/simplify-session-and-template-creation/web-editor 的 index.html SHA-256 为 `55E47497A39DA5717AAEC28BF0B992046ADCD03D697D29C662D05EEABB29800C`。本机日志在 `%TEMP%/aliasux-*.txt`，对应后缀 editors-rust、workspace-build-rust、editor-fixture、workspace-views、workspace-app、workspace-clip 和 editor-web-build。
- Android 配对脚本支持在 receipts.json 中指定编辑器，例如 `{"label":"template-focus","view":"templateEditor","templateName":"general","focus":"systemPrompt"}`。邀请和群输入框用 groupId，建群不传 ID。脚本检查包内 CLI 方法目录，再按同一目标核对焦点并采集截图。脚本仅通过语法检查，已有正式版未替换，未新开第二个应用。

## 12 月 17 日增量验收

沿用上表的 test 数据根及原群。本机 AliasAgent CLI 发请求，Windows 按 PID 只读采集可见窗口，Android 校验前台包及配对身份后截屏。每次先清理上一组。本组 25 张图包括缺陷现场和修复后结果。

[桌面构建](evidence/editors/ui-build.json) · [脱敏请求和读回](evidence/editors/cli.json) · [首次手机读回](evidence/editors/android.jsonl) · [四组配对构建](evidence/editors/paired-builds.json) · [PNG 校验表](evidence/editors/screens.sha256)

### 主动停机

旧版 1.7.0 在 01:10 接受本机 [core.shutdown](evidence/editors/daily-stop.json)，核心 10244 退出码 0。旧壳 47144 随即从 HiddenToTray 进入 CoreCrashed，[误切到错误页](evidence/editors/before-shutdown.log.txt)。修复后核心只在接受本机停机请求时发出本次启动专属信号。壳同时核对信号和正常退出，保留真实异常告警。

托盘态和信号区分由桌面单元测试覆盖。在[隔离构建](evidence/editors/shutdown-build.json)对核心 6136 发相同的 CLI 请求，[实际窗口](evidence/editors/shutdown.log.txt)进入 Stopping，壳退出 0，[无异常通知、无遗留进程或监听](evidence/editors/shutdown-cleanup.json)。本机已装正式版未替换，按用户最新要求保持关闭。

### 群聊与编辑器

| 覆盖 | 实际结果 | Windows | 已配对 Android |
| --- | --- | --- | --- |
| L03、S07–S09 | 树与改名见上表。只删除本组临时群 88a91d36-aaeb-48e6-b56e-0b5c3a851232，原有三群仍在。取消改名、保留选中和 Escape 由 SessionList 组件覆盖 | [列表和建群](evidence/editors/pc-create.png) | [删除后列表](evidence/editors/android-after-delete.png) · [新建](evidence/editors/android-create.png) |
| 图片失败恢复 | solo 不支持图片。ux-photo-171 用过期的能力预期被拒绝，RPC -32602。随即发 ux-text-171，序号 1、2 仅有用户文字和回复。发送锁与草稿恢复另由组件测试覆盖 | [文字恢复](evidence/editors/pc-text.png) | [同群结果](evidence/editors/android-text.png) |
| 点名、协作、加人 | team 的 ux-named-171 对应序号 3。首条回复 4 的作者为指定评审 616348be-76a7-41cc-940a-2aea29090567，随后 5、6 的作者为群主。成员、父子关系与权限见上表 | [点名](evidence/editors/pc-named.png) · [邀请](evidence/editors/pc-invite.png) | [同群](evidence/editors/android-compose.png) · [邀请](evidence/editors/android-invite.png) |
| 模板字段 | 项目经理的说明和高级字段可定位，手机只有一个活动编辑器 | [模板](evidence/editors/pc-template.png) | [说明](evidence/editors/android-prompt.png) · [高级](evidence/editors/android-advanced.png) |

使用本机 49399 的确定性 [review-model 响应](evidence/editors/ui-model.jsonl)。相同回复文本来自固定输出，按作者、序号和发送标识核对路由。本组不评价真实模型的分工质量。[桌面清理](evidence/editors/ui-cleanup.json) · [模型服务清理](evidence/editors/ui-model-stop.json)

### 键盘与换机

1. Android 复用既有授权，隔离宿主和 CLI 1.7.1-rc.1 搭配本次 mobile-fixture worker 与配对 Web。初次字段可聚焦但 IME 未显示。只关闭模拟器硬键盘后仍为 [inputShown=false](evidence/editors/ux-ime-1217.jsonl)，[截图](evidence/editors/android-no-keyboard.png)未计入键盘通过。临时改变的 AVD 设置和操作清单已恢复。
2. 仅在只读模拟器的 acceptance 包与专用测试来源，CLI 聚焦后由系统输入法服务显示真实键盘。未注入按键或输入文本。[读回](evidence/editors/ux-keyboard-1217.jsonl)显示视口 490，输入法打开，[高级项](evidence/editors/android-ime-advanced.png)、[群输入](evidence/editors/android-ime-compose.png)、[邀请](evidence/editors/android-ime-invite.png)均能看到聚焦字段和主要操作。[收起键盘后](evidence/editors/android-ime-hide.png)恢复 728，复现额外的原生换机栏。[原手机面板](evidence/editors/android-current-computer.png)在未修改时仍提供重连，[原桌面面板](evidence/editors/pc-access.png)也保留作对照。
3. 修改后，[搜索框和软键盘](evidence/editors/android-search.png)的可用高度 490，保存与取消均完整可见。[末个可选工具](evidence/editors/android-last.png)聚焦后滚动到底部，最后一行必带工具也在视口内。键盘收起时视口恢复至 772，原生栏不再占用 44。模板和[邀请页](evidence/editors/android-collapsed.png)两项主要操作均实测高 44 CSS px，位于系统导航区之上。错误聚焦、保留编辑及逐层返回由 TemplatesPage 测试覆盖。[手机状态与哈希](evidence/editors/ux-switch-1217.jsonl)
4. [桌面连接手机](evidence/editors/pc-connection.png)和[手机当前电脑](evidence/editors/android-switch.png)各有一个入口。配对端显示当前地址、换电脑和已配对设备，无改动时不显示重连。桌面[工具末项](evidence/editors/pc-last.png)的焦点和底栏均可见。[构建](evidence/editors/final-build.json) · [CLI](evidence/editors/final-cli.jsonl) · [退出](evidence/editors/final-cleanup.json)
5. 配置差异、改回、无效输入、外部改动、断连和邀请失效提示、取消保留草稿、重复点击只提交一次、结果未知先读回均有 MobileAccess 测试。组合手机导航验证关闭面板、系统返回和将换机交给原生层时仍在原聊天，草稿保留，仅请求状态。新页面和 APK 协商换机入口，旧页面仍有原生入口。

Web 生产构建、配对构建、TypeScript、Rust editor_tool_metrics、模板末项与连接面板定向测试通过。Android acceptance APK 编译成功，7 项 Android 单元测试通过。日志在 build/simplify-session-and-template-creation/editor-evidence 和 %TEMP%/aliasux-switch-*.txt。四组模拟器和监听清理回执分别为[首次](evidence/editors/ux-editor-1217-cleanup.json)、[硬键盘](evidence/editors/ux-ime-1217-cleanup.json)、[输入法](evidence/editors/ux-keyboard-1217-cleanup.json)、[换机栏修复](evidence/editors/ux-switch-1217-cleanup.json)。

### 连接交界与待验项

按[提案范围](proposal.md)与[配对引导](../2026-12-17-clarify-mobile-pairing-recovery/tasks.md)、[隧道恢复](../2026-12-19-stabilize-mobile-tunnel-recovery/tasks.md)共享证据。下列缺口依任务 5.5 单列，历史截图不计作本轮通过。

- L07、N07 由 Android 冷启动复用已有授权及实际 WebSocket 连接覆盖。L11 的写入断点见[加人断线](#加人断线)。真实公网中断、后台恢复和换址由隧道恢复任务 4.2 追踪。
- M01 两端状态见本轮截图。M02–M06、M12 有配置与断连确认组件证据，公网启停、外部管理页和真实重连未操作。M07–M11 邀请到期、打开链接、撤销与重新配对沿用[相邻清单](../2026-12-19-add-android-mobile-client/gui-parity.md)的状态，未变更设备授权。
- N01–N06、N08 的相机授权、扫码、换机成功、失败返回与重试无相应 CLI 操作。N04 此轮覆盖到原生交接时页面状态，未操纵系统扫描器。原生换机完整路径由配对引导 2.1 继续跟踪。
- G01 的旧群缺群主修复有 Rust 与组件证据。CLI 不创建这种历史数据，未取得两端真实截图。L03 宽屏拖动、S08 和 S09 菜单取消及实际系统返回手势不在 CLI 能力内，未将组件结果算作真机操作。
