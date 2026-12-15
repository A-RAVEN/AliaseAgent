# 父子群和跨群协作实施记录

## 兼容性盘点

- 统一会话的 store/sessions.rs 从普通列表排除 parent_session_id 非空的子运行，delete 按该字段递归排空。chat/model.rs 创建的旧运行继续级联。parent_group_id 只表示组织关系，不能参与上述两条路径。
- store/members.rs、sessions.rs 负责初始群主、转让、移除和唯一成员判断。chat/group.rs 的 roster、chat/work.rs 的工作鉴权、chat.rs 的回合检查以及 group_execution.rs 的候选调度要区分群主和运行成员。旧客户端的 group.update 不能直接替换外部群主。
- store/messages.rs、chat/model/projection.rs 和 chat/external/delivery.rs 消费作者与可见性。外部作者使用参与 ID，内部成员计数、模板切换和线程只看 group_members。公开消息关联沿用 group_task_evidence。
- group.task.get 以目标发送为键，work_audit 按执行和调用记录授权，二者缺少来源与目标间的连接。新增委托映射和独立审计，删除目标后仍能查到最小终态。操作者和模型入口分开，手机不开放管理及诊断。

## 组件及现场准备

基线 build/child-baseline.log 记录未注册 RPC，接入后 build/child-store.log 通过 6 项。build/child-cross.log 通过 13 项。build/child-native.log 验证迁移中断回退与重开、同群两请求定向停止、来源授权及验收版本检查、撤销后拒绝重放、精确读取排除无关公开和私有消息。后续 Agent 默认使用独立目录，显式共享仅限来源已指定的目录。

验收前无运行中的 AliasAgent、模拟器、ADB 设备或 49173、55224、5558、5559、19445、19466 监听。保留原 Edge，3425 网关未启动。此前同名 change 没有实际验收结果。隔离根 %TEMP%/aliasagent-children/aliasagent-test-work 用只读 SQLite 备份导入 v26，另存旧程序 v26。PC 先建立双群、追问和授权，在同一数据根定位父群、外部主持群和内部主持群。Android 复用同一批回执。

## 真实委托与撤单

2026-12-14 在 Windows Debug 桌面壳、Rust 核心、Magpie 网关可用的 deepseek/deepseek-flash 上执行。CLI 参数为 `--profile test --port 49173 call`。根目录、构建 SHA-256 见[首轮](evidence/builds.json)与[复核](evidence/recheck-builds.json)。所有群操作通过 AliasAgent CLI 发起。原库只读比对，保留隔离根数据库、原模型快照和各次日志。

1. 用 template.derive [派生模板](evidence/template.json)，用 group.create [建立开发群](evidence/create.json)。群主 A。group.send [首轮输入](evidence/request.json)使用 inventory-1，[回执](evidence/accept.json)触发序号 114。A 在 115–119 发布和认领总任务。A 本身仅在开发群运行，[群列表摘录](evidence/groups.json)中子群的内部成员分别只有 B、C 和 D。
2. A 用工具创建两个子群并连续发出请求。外部主持的「库存复核」收到 121，A 发布 122、123。内部主持的「补货判断」收到 124。B 在 126 认领，D 在 128 回复补 5，C 在 130 认领。B、C 的写文件审计均为 finished，交付分别是 [109](evidence/before.txt) 和 [100](evidence/after.txt)。A 在 145、147 明确确认两项。D 在同一成员中接续 150 的追问，在 152 回复 105。A 在 157 确认本群工作，159 汇报。见[数据库公开时间线与私有调用编号](evidence/timeline.json)、[按来源发送查询的委托](evidence/delegations.json)和[逐项回执](evidence/receipts.json)。
3. 用 group.view 的 capturedAt 调用 context.detail，原始响应留在隔离根上级目录 ctx-A.json 至 ctx-D.json。[快照摘要](evidence/context-check.json)列出模型、时点、上下文占用与哈希。A 的 32 条上下文消息中有外部读取数据，父群公告校验码只出现在 A 的快照。B、C、D 各为 10、8、4 条。C 的私有写入调用 ID 只在 C 出现。外部读取只选公开文本，不传工具、附件或思考字段。公开发言人自行写入正文的路径是文本，未赋予文件访问权。
4. 同一来源请求[重放](evidence/replayed.json)仍为 114。另用 group.participant.grant 和 group.participant.revoke 核对[无亲缘群只读邀请和撤销](evidence/revoked.json)。首轮 121 的 stopReason 留有 no_members，原因是旧调度把关闭自动反应等同于无人发言。修复后按已启动的定向成员判断，保留原回执。
5. 同根重启，用 [isolation-2](evidence/cancel-request.json) 产生同一目标群内两笔发送。B 认领后，A 对 166 撤单。C 对 168 正常回复「保留C-100」，stopReason 为 all_passed。A 再次发送相同键和内容，[三条发送审计对应两笔目标请求](evidence/stop-requests.json)，[目标回执](evidence/stopped.json)可区分 cancelled 和 completed。来源任务按输入要求记为 failed 并说明原因，未把取消报成成功。[最终数据库核对](evidence/final-state.json)未结工作、在途工具和请求均为零。

## 界面与清理

桌面用 workspace.show 指定 target=group 和 groups.json 中的 id，随后用 scripts/capture_windows_release_window.ps1 只读采集同一窗口。首轮壳 PID 7112，核心 440/19988。[开发群](evidence/pc-home.png)、[库存复核](evidence/pc-review.png)、[补货判断](evidence/pc-restock.png)。撤单复核壳 27540，核心 13280/25212，[同群定向停止](evidence/pc-cancel.png)。两次壳退出码均为 0。

桌面退出后，用已有 android_paired_acceptance.mjs 的 --stage2 --network-ready --group-receipts=children 模式做配对验收。复用 rc.7 的 host、CLI 和既有配对，在同一根运行本次单独构建的 mobile-fixture worker 和 paired-acceptance Web。使用 group.task.get 读回原 ID 和终态，再通过 workspace.show 打开群。没有浏览器操作或 ADB 输入。

- [设备与定位记录](evidence/groups.jsonl)关联真实模拟器 APK、Web 哈希、根和截图哈希。[开发群子群入口](evidence/android-home.png)、[追问与内部主持回复](evidence/android-follow.png)、[撤单和未中断的 C](evidence/android-review.png)。定位到群后显示当前时间线，包含首轮之后的消息。
- 首次手机窄屏隐藏了桌面标题里的外部群主标签。把身份移到手机常显的群关系栏，保留电脑管理提示。只对 168 对应的库存群复核，[修正截图](evidence/android-owner.png)及[关联记录](evidence/owner.jsonl)。四张原始手机图均通过哈希比对。
- 两次设备[清理](evidence/android-cleanup.json)均[完成](evidence/owner-cleanup.json)。CLI 验收一次只开一个实例。保留用户原有 Edge。启动的网关 21496、桌面壳及派生核心、配对核心、模拟器、代理及本次启动的 ADB 服务已退出。3425、49173、55224、5558、5559、19445、19466 无监听。

## 升级、回退与验证范围

v26 的 7 个会话、12 个内部成员、113 条消息、7 项工作及其他历史记录逐字段[对照](evidence/migration.json)，未缺失记录，quick_check 正常。升级事务中断和重复打开有独立组件用例。用[同哈希快照](evidence/rollback-sha.json)和保留的 v26 核心、CLI 做回退。首次把数据放入程序目录，旧 worker 4008 命中[路径保护](evidence/rollback-error.txt)退出 1。仅把同一副本放入同级 recovery 目录后，壳 29856 成功显示，[核心就绪](evidence/rollback-ping.json)并读出[原 7 个群](evidence/rollback-sessions.json)，[回退窗口](evidence/rollback.png)，退出 0。回退使用当前 Web 兼容旧核心，未替换实际工作库。

- Rust CLI 5 项通过。核心全量首次 159 项通过，2 项失败，2 个要求单独 DLL 的网关测试忽略。缺少模板选项、精简 v22 库缺 sessions 表均已修复，原失败用例通过。build/child-hardening.log 25 项、child-access.log 13 项、child-final.log 8 项均通过，各批有重叠，不累加。后者覆盖授权前历史和分页、撤权、交错请求、陈旧验收、层级冲突、重启查账和远程拒绝。最终 Rust Debug 构建通过。
- Web 群聊和协议 6 个文件 119 项通过，手机标志改动后补验对应组件通过。最终 TypeScript 和 Vite 构建通过。Vite 仍提示部分包大于 500 kB。
- 已配对设备沿用原有聊天范围。新管理与委托诊断方法不加入手机白名单。隐藏上级、撤销元数据过滤和错误请求按组件证据记录。最终远程过滤和审计原因细化后没有再执行整套设备流程。CLI 只能直接定位群，不能点开折叠管理表单或模拟单击层级链接，交互由组件用例覆盖。实际模型验收只覆盖上述网关，未使用真实 Codex 账户或触发长上下文压缩。运行器交付、历史可见性、嵌套预算与失效校验使用 Rust 组件测试。

## 补验会话树

2026-12-14 复用 %TEMP%/aliasagent-children/aliasagent-test-work 下已有的开发群与子群。此前截图为平铺列表。本次只核对列表展示与定位，未再次调用模型或提交工作。开始前无 AliasAgent 实例、模拟器、配对核心或验收浏览器，保留既有 Edge。

- 桌面 Debug 壳 14108，派生核心 10004、10496，端口 49173。[session.list](evidence/tree-list.json) 中有独立群排在两个子群之间。用 CLI [workspace.show](evidence/tree-show.json) 定位库存复核，[实窗](evidence/pc-tree.png) 显示开发群下方连续排列的两个子群，选中的库存复核有高亮，独立群仍在根层。[制品哈希](evidence/tree-builds.json)。壳退出 0 后再启动配对环境。
- Android 已配对 APK 1792，模拟器启动进程 11620，rc.7 host 16404，当前 mobile-fixture worker 40844，端口 55224。现有配对验收脚本在会话列表模式下用 CLI session.list 核对原群与上级，不发导航命令，在首屏只读采集[手机列表](evidence/android-tree.png)。同根两个子群均显示在开发群下。[设备和截图记录](evidence/tree-android.jsonl)、[制品](evidence/tree-mobile-builds.json)、[清理](evidence/tree-cleanup.json)。核对截图哈希、归属进程退出和端口释放，关闭本组启动的 ADB 服务。
- SessionList.test.tsx 7 项通过，npm run build 通过。CLI 未提供模拟侧栏按钮的接口，折叠、切换、改挂及隐藏上级等行为用组件测试核对。树按最近活动排列，客户端此次挂载期间保留折叠选择。为给窄栏标题留空间，四级缩进后保持相同左边距，仍能继续展开下一级。
