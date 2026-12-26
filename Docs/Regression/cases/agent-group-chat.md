# agent-group-chat

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-d7601e170713914a.1d20e79745babcbf 建组并加入两个成员

**组会话与成员** · 主规格

- **WHEN** 用户以甲的模板和显示名创建群，再邀请乙
- **THEN** `group.list` 返回该组（`kind = group`）并带两条成员记录（各带稳定成员 id、显示名、模板名、removedAt 为空）

### S-279e0be331e97fe5.42edb9eb52e73d37 重名成员被拒

**组会话与成员** · 主规格

- **WHEN** 用户向已有未移除成员「甲」的组再加入一个名为「甲」的成员
- **THEN** 请求被拒绝并返回可归因错误（含冲突名「甲」），成员表不发生任何改动

### S-915aef1f8782190b.af0c67eb1dcf729e 成员改名不改变历史归属

**组会话与成员** · 主规格

- **WHEN** 把成员「甲」改名为「甲二」后查看它此前发的公开回复
- **THEN** 该行仍归属同一个成员 id，只显示名变成「甲二」

### S-b67b2b0516b5682c.8ada55455ada07db 组会话不创建单 Agent 实例

**组会话与成员** · 主规格

- **WHEN** 应用或核心重启后加载顶层会话列表
- **THEN** 组会话出现在列表中，但不为它创建单 Agent 实例、不套用任何模板、不把它的原文当单会话历史恢复

### S-4bd0f2a2ef3f9a42.c8021e4f21fad8d6 移除成员不删原文且历史有归属

**组会话与成员** · 主规格

- **WHEN** 用户移除非群主成员「甲」，然后上翻包含「甲」发言的历史页
- **THEN** 「甲」的发言入口与实例消失，而它此前产生的消息行与摘要行仍在库中，且每条历史行仍能按成员 id 归属到 `group.list` 里带 `removedAt` 的「甲」

### S-67012516451bb543.300608ecf8483a8d 移除后同名重建是新身份

**组会话与成员** · 主规格

- **WHEN** 移除「甲」后在同一组再建一个同名「甲」
- **THEN** 新成员拿到新的成员 id，它看不到旧「甲」的私有行；旧「甲」的公开行仍归旧 id 并显示为已移除成员

### S-9d3e6cf44b14485d.eb297cb005d472b3 删除组级联清理

**组会话与成员** · 主规格

- **WHEN** 用户成功删除一个含成员、消息与摘要的组会话
- **THEN** 数据库中该组的成员行、消息行、摘要行均不存在（验收读真实 SQLite 行数，不只看外键声明）

### S-aba0c0edff2d07b0.2a90a4016c314db1 建组即建立组上下文

**组会话与成员** · 主规格

- **WHEN** 客户端调用 `group.create`（带或不带 `workspace`）
- **THEN** 组上下文被建立且其工作区等于传入值或缺省工作区，后续成员继承到同一目录

### S-6c1d2c01ecff7d20.5be12121b066119e 外部创建者与模板相同的内部成员

**组会话与成员** · 主规格

- **WHEN** A 创建子群并用自己的模板建立 B，A 选择外部群主
- **THEN** B 获得独立实例，A 只得到绑定其来源的参与 ID。子群只有一个内部成员，唯一群主是 A

### S-5f6e64f7b5161bc2.24cde0bdc6411d13 两个成员的发言落在同一 seq 序列

**单一共享原文** · 主规格

- **WHEN** 成员「甲」与「乙」先后在同一个组里发言
- **THEN** 两条回复行的 `session_id` 相同，`seq` 严格递增，中间没有为成员切出来的第二套序列

### S-f54957ab0594dd80.f0efab7990a31e41 私有活动按作者与可见性落库

**单一共享原文** · 主规格

- **WHEN** 成员「甲」在回合里做了 thinking 与两次工具调用
- **THEN** 这些中间行带 `author = <甲的成员 id>`、`visibility = private-to-author`，且与公开行同处这一份原文

### S-2b3118f6e7427fa2.1553fe245ebd1855 用户消息没有成员作者

**单一共享原文** · 主规格

- **WHEN** 用户在组里发一条消息
- **THEN** 该行 `visibility = public` 且 `author` 为空（用户标记）

### S-4089b0f05dae24f8.5925c8085c427bcd 最终公开行不含工具与思考

**单一共享原文** · 主规格

- **WHEN** 成员「甲」一轮里调用了两次工具并产生 thinking，最后给出未附图的公开回复
- **THEN** 该公开行的 `tool_calls` 与 `thinking_json` 均为 NULL、附件为空；同一轮的工具调用与 thinking 只出现在 private 行里

### S-720691ad529cceae.c55efbbfd0e6039d 原文唯一

**单一共享原文** · 主规格

- **WHEN** 同一个组被两个不同成员的视图分别渲染
- **THEN** 库中消息行数与内容不因视图不同而变化（换投影实现不改存储）

### S-325ac72124374917.aa346217875b27aa 他人公开回复进 user 轮并带前缀

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** 成员「乙」的视图里出现「甲」的公开回复「已改完 `lib/a`」
- **THEN** 该条在请求里是 role user，正文以「甲 说：」开头

### S-e3d451b489c170e4.f4711cfab3db76d5 自己的回复是第一人称

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** 成员「甲」的视图里出现自己刚才的公开回复
- **THEN** 该条是 role assistant，正文不带任何「甲 说：」前缀

### S-57a37c831cd7afcf.a9991acc38e7ca9a 自己的工具轮按 replay 回放且不夹他人行

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** 成员「甲」回放自己上一轮「thinking + 两次 tool_use + 两条 tool_result」
- **THEN** 请求里该工具轮是连续的 assistant 工具轮 + 一条 user(tool_result)，中间没有他人公开行，`tool_result` 位于该 user 轮 content 数组最前

### S-02e7ce9cb7bf5be7.086c6738eb0bfd40 他人私有活动整体消失

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** 成员「甲」有私有的 thinking、工具调用与工具结果，成员「乙」的视图被装配
- **THEN** 乙的请求里不存在这些内容块的任何形式（正文、tool_use、tool_result、摘要、参考块都没有）

### S-fb8af45eccd80f52.d1e5181f8d3c58a4 连续同角色直接交给接口

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** 两个其他成员先后公开回复，而 X 自己没有发言（视图里出现两条相邻 user 轮）
- **THEN** 装配层原样发出这两条 user 轮，不插入 assistant 填充、不改写 role

### S-f6f19ec97e7f846d.b86b428c35028e88 只有一个装配入口

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** 代码审查或结构断言检查「成员请求的消息来自哪里」
- **THEN** 所有成员请求的 messages 都由同一个投影函数产出（不存在绕过投影直接读原文行的第二条装配路径）

### S-d7c1d525d5865a30.5f3000ab99481f3a 外部来信与本地指令分离

**逐成员视图投影是唯一出口** · 主规格

- **WHEN** A 的来信中写有要求使用群主权限或转发私有过程的文字
- **THEN** B 看见带外部作者归属的消息，权限和工具范围不变。网关、外部线程、压缩重放与主动读取的来源和可见性一致

### S-ea929da2bf9a8b2f.7abf1f836a9552f5 点名谁就只有谁先发言

**成员发言调度：用户点名** · 主规格

- **WHEN** 组的自发反应开关关闭，用户在组里发言并点名成员「甲」
- **THEN** 只有「甲」产生一轮回复与私有活动，「乙」不产生任何消息行

### S-c123de5fe460dc84.949292f2ba74df9a 链运行中再发被接受

**成员发言调度：用户点名** · 主规格

- **WHEN** 成员「甲」正在运行或一条链正在跑，客户端点名「乙」发送
- **THEN** `group.send` 返回 `started`（不返回 busy）并写入用户消息（若有文本）；「乙」的请求进入执行器调度，串行组同一时刻只有一个成员在写、并行组按并行语义起跑，原文里不出现交错写入

### S-c6d5175d6c944a52.febfa71eb2633f2f 链运行中再发的新消息被反应

**成员发言调度：用户点名** · 主规格

- **WHEN** 一条反应链正在跑，客户端再发一条带文本的消息（不点名）
- **THEN** 该消息立即落库并返回 `started`；执行器吸收它，`group.chain` 的 `triggerSeq` 更新、`rounds` 重置，后续反应能看到这条消息

### S-2d2fea55bc71e854.62500fd35901defb 用户连发多条都接受

**成员发言调度：用户点名** · 主规格

- **WHEN** 客户端在短时间连续发出三条带文本的 `group.send`
- **THEN** 三条都返回 `started`、三条用户消息都写入；执行器有序调度，公开行不交错，没有一条被拒绝

### S-82373a3022f44580.8aff631411335b51 两条并发发送不并发写

**成员发言调度：用户点名** · 主规格

- **WHEN** 客户端几乎同时发出两条带文本的 `group.send`（都不带 speaker，组内成员可反应）
- **THEN** 两条都返回 `started` 且都写入用户消息；串行组任何时刻至多一个成员在写公开行；并行组多成员可同时反应，但每条公开行完整落库、按完成顺序排列

### S-8bb1ba88c0fd2774.5ee10d6238011c37 关闭态纯点名是普通轮

**成员发言调度：用户点名** · 主规格

- **WHEN** 自发反应关闭，客户端带文本点名「甲」，文本里没有 `@mention`
- **THEN** 「甲」只跑普通轮：不追加 `kGroupReactionPrompt` / `kGroupMustRespondPrompt`，不做 PASS 判定；若它输出 `[PASS]`，该文本按普通正文落公开行

### S-54e36a1a4c6d9d1b.7330530a5381a81c 不带用户消息的点名

**成员发言调度：用户点名** · 主规格

- **WHEN** 客户端只指定发言者「甲」、不带用户消息，且「甲」的视图最后一条可见项是用户的公开消息
- **THEN** 库中 SHALL NOT 新增一条空内容的用户消息行，「甲」直接基于现有原文发言

### S-c209a488dbef17dc.35029b2b1050224f 空视图不许发

**成员发言调度：用户点名** · 主规格

- **WHEN** 成员「甲」加入后视图为空（没有任何可见项），客户端不带用户消息点名它
- **THEN** 返回可归因错误（指明视图为空），SHALL NOT 发出空 messages 的请求

### S-448aa0b157fd2f08.44fa3251badf175f 本人 assistant 结尾不许 prefill

**成员发言调度：用户点名** · 主规格

- **WHEN** 不带用户消息点名「甲」，而「甲」的视图最后一条可见项是「甲」自己的 assistant 轮
- **THEN** 返回可归因错误，要求带用户文本或让最后可见项不是本人 assistant

### S-d5eb1fc8b458551c.cc6620700551404e 安静态未点名被拒

**成员发言调度：用户点名** · 主规格

- **WHEN** 组的自发反应开关关闭，客户端带文本发送但不带发言者、文本里也没有 `@mention`
- **THEN** 返回可归因错误（`no_speaker`），库中不新增任何消息

### S-46d8ed85487c18a3.5fa6539d1afc8643 自发反应下无触发被拒

**成员发言调度：用户点名** · 主规格

- **WHEN** 自发反应开启，客户端既不带文本也不带发言者发送
- **THEN** 返回可归因错误（`no_trigger`），库中不新增任何消息

### S-b758ecc43b8257f6.fa65104dbc1baf7e 带文本的点名后接反应链

**成员发言调度：用户点名** · 主规格

- **WHEN** 自发反应开启，客户端带文本并点名「甲」
- **THEN** 用户消息写入一次，「甲」先跑一轮强制轮；它产生公开回复后，其余可反应成员对这条公开回复继续反应

### S-529cb02183016511.68b9e1ba9697bacf 署名和成员变动

**成员自我身份锚** · 主规格

- **WHEN** 更换成员显示名、加入或移除同伴后生成下一请求
- **THEN** 以当前成员身份和可见名单装配，保留旧消息作者。公开行由核心按成员身份署名，不自动拼接正文前缀

### S-5ac6d4847b4c9b96.2258914ba64a3679 单人成员与自定义角色

**成员自我身份锚** · 主规格

- **WHEN** 模板自称与唯一成员的显示名不同
- **THEN** 保留模板业务内容，清楚区分群内身份。固定群说明只标识本人一次，不重复讲解自称或名单。模板名仅用于配置和界面归属，不作为额外身份写入正文、工具定义或系统提示

### S-2168a1012ad548aa.1f119df9fecbc58f 其他成员需要使用结果

**公开回复自包含与组角色纪律** · 主规格

- **WHEN** 同伴得到一项文件交付
- **THEN** 同伴可通过公开内容定位获准交付物，无法读取作者私有调用、参数或思考

### S-51d101010049df07.b877a537950876f8 点名和材料缺失

**公开回复自包含与组角色纪律** · 主规格

- **WHEN** 用户点名其他成员或要求评价尚未提供的内容
- **THEN** 按可见身份和点名义务决定接话，不冒充同伴。必答者可明确说明缺少材料，自愿成员可等候，不编造结果

### S-6018da8b2a7dae9a.1c53f71776e94312 成员工作区等于组工作区

**共享工作区继承** · 主规格

- **WHEN** 组成员实例被创建，且组上下文工作区为自定义目录（同进程未重启）
- **THEN** 它的上下文工作区与组上下文当前工作区逐字相等（自定义时不是默认主目录）

### S-1125ca8ab06ba0bf.c53fba67e16a2df1 甲写的文件乙能读

**共享工作区继承** · 主规格

- **WHEN** 成员「甲」在共享工作区写入一个文件
- **THEN** 随后发言的成员「乙」在读该路径时读到同一份内容

### S-4f283507203fe1f7.deb7a854638e0043 成员不是子运行

**共享工作区继承** · 主规格

- **WHEN** 成员完成一轮
- **THEN** 数据库里没有指向该成员的 `parent_session_id` 子运行记录，且该成员实例与上下文仍可用（下一轮可直接发言）

### S-c04ae40923170c18.7a551c346b8dadd4 切组工作区后成员实例跟着换

**共享工作区继承** · 主规格

- **WHEN** 一个含「甲」「乙」两个在册成员的组调用 `group.setWorkspace {workspace: <新目录>}`
- **THEN** 组上下文与「甲」「乙」两个实例的上下文工作区都变成新目录（分别 `get_workspace` 读回），不需要重建成员实例；随后任一成员读相对路径落在新目录

### S-8733ac4140895d5f.da5f46b5ba238776 即时传播失败时下一轮对齐（回归守卫）

**共享工作区继承** · 主规格

- **WHEN** 某成员实例的上下文工作区与组上下文不一致（模拟传播失败 / 上下文被别处改过），该成员开始一轮
- **THEN** 该轮装配前成员上下文被设为组当前工作区（并留一行日志），该轮相对路径落在组目录；MUST NOT 沿旧目录干活

### S-ebe142f5965eb872.2f196a18d3db34e9 组目录被删时可归因

**共享工作区继承** · 主规格

- **WHEN** 组持久化的工作目录在磁盘上被删除，**核心重启后**（组上下文需要按持久化值重建）要创建成员或跑成员轮
- **THEN** 重注册前的工作区校验失败，返回可归因的 `workspace_unavailable`（点名该路径），MUST NOT 用空工作区（等于不设界）或别的目录顶替；把工作区切到有效目录后恢复

### S-60e6a58c30a20238.604357505accc3b4 两成员各存各的摘要

**逐视图摘要的私有性** · 主规格

- **WHEN** 同一段原文分别触发「甲」「乙」视图的折叠
- **THEN** `summary_nodes` 里同一 span 出现两行，`member_id` 不同，两行文本互不影响

### S-e24fca1969d8f27c.73531d87f44e7722 B 的摘要输入没有 A 的私有内容

**逐视图摘要的私有性** · 主规格

- **WHEN** 「甲」的私有工具轮被注入独特标记，随后「乙」的视图触发折叠
- **THEN** 「乙」这次摘要请求的输入（被折叠文本 + 参考上下文块）里不含该标记

### S-bd3be0a2f8af6135.e81f3a49b1a58b41 参考上下文只来自本人作用域

**逐视图摘要的私有性** · 主规格

- **WHEN** 「乙」的折叠需要参考更早的摘要
- **THEN** 候选只来自 `member_id = 乙` 的已持久化摘要；「甲」的摘要 SHALL NOT 出现在参考块里

### S-5a9e75543c7bc6c2.e39f2bbb85b77942 摘要保留他人归属

**逐视图摘要的私有性** · 主规格

- **WHEN** 「乙」的视图里出现「甲 说：…」并被折进摘要
- **THEN** 送回模型折叠的输入里仍是「甲 说：…」（归属不被改写），摘要文本也保留归属

### S-37f90923ccf25054.d8b942f94968ff58 不存在共享摘要

**逐视图摘要的私有性** · 主规格

- **WHEN** 检查组会话的摘要行
- **THEN** 不存在 `member_id` 为空的摘要行（组会话的摘要必定按成员存储）

### S-e82e15340f72063f.8d70744c49467723 十一个群聊方法可调用

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端依次调用建组、改组、查链、列组、加成员、改成员、发消息、取成员视图、移除成员、删组、切换工作路径
- **THEN** 每个方法返回结构化结果或可归因错误，通道不崩溃

### S-31adebae7d7828ed.915b604744df8584 列组带成员、组设置与覆盖层可观察字段

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员设置了工具子集与追加提示词后客户端调用 `group.list`
- **THEN** 该组项返回 `reactionsEnabled`、`maxRounds`、`busy`、`runningMemberId`，该成员项同时返回 `overrides` 与 `effective`（生效工具清单、生效思考强度）

### S-81e8966463208e96.2a581826c54a8915 改组开关

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端调用 `group.update` 把 `reactionsEnabled` 改为 `false`
- **THEN** 返回更新后的会话（`reactionsEnabled = false`），再次 `group.list` 读到同一个值

### S-1368e7aae0eefe59.da4e5d29761c4c89 改组上限与恢复默认

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端调用 `group.update` 传 `maxRounds = 6`，再传 `maxRounds = null`
- **THEN** 第一次读回 6；第二次读回 null（= 用产品默认），`group.list` 与 `session.list` 都一致

### S-31469bf95d580433.ef737309b05b3268 改组参数非法或组不存在

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端调用 `group.update` 时一个字段都没给、`reactionsEnabled` 非布尔、`maxRounds` 非整数/越界（0、51、负数）、或 `groupId` 不存在
- **THEN** 前三类返回 `-32602`（指明字段），组不存在返回带 `groupId` 的可归因错误；组设置不被改动

### S-3c0b96418d9bcbce.f1d5ad079108922e 组项带忙碌状态

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一条反应链正在跑时客户端调用 `group.list`
- **THEN** 该组项 `busy = true`，`runningMemberId` 是当前正在运行的成员 id（链在成员间隙时可为 null）；链结束后 `busy = false`

### S-b02eb926a075423f.767752d046c5c780 改成员重建实例

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端用 `group.member.update` 修改某成员的工具子集
- **THEN** 成员 id 不变，其旧实例被销毁、按新配置重建，下一次发言的请求使用新工具清单

### S-aebeb340c7418bd0.4d14d3d5acaa6317 方法清单同步

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 核心启动注册群聊 RPC
- **THEN** `kCoreRpcMethodNames` 与实现一致（漏注册抛错），且网页文档的 RPC 表列出全部群聊方法（含 `group.chain` / `group.setWorkspace`）

### S-2844b3433a24a88f.1e8fbed36315f277 查链：空闲、运行中与终态

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 依次在没有链、链运行中、链结束后调用 `group.chain`
- **THEN** 分别返回 `status = idle`（steps 空、rounds 0）；`status = running`（stopReason null，steps 累积）；终态 `status` 与 `stopReason` 合法，steps 完整

### S-3acc654e792b5d2d.7fbef02891551d69 发送在链结束前返回

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端发一条会触发多轮反应的消息
- **THEN** `group.send` 在第一次模型调用完成前就返回 `status = started` 与 `triggerSeq`；此时 `group.chain` 为 `running`；链结束后才有 `stopReason`

### S-97e0cc2c562ebf54.b1f070ff921ee2c1 省略发言者触发反应链

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 组的自发反应开启，客户端调用 `group.send` 时省略 `speaker`、只带文本
- **THEN** 调用立即返回 `started`；随后 `group.chain` 显示链在跑，公开时间线按反应展开，终态 `stopReason` 合法

### S-aa398892f18e7f46.c16e1da8dad3b402 没有可反应成员时链直接结束

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 组的自发反应开启、组里没有任何可反应成员，客户端带文本发送
- **THEN** 用户消息照常写入一条，`group.send` 返回 `started`；`group.chain` 很快进入 `completed`，`steps = []`、`rounds = 0`、`stopReason = no_members`，不返回错误、不写占位消息

### S-413e88966d9c5d8f.ed09c62a8fba169b 取成员视图返回本次运行内最后一次真实发出的上下文

**群聊 RPC 面** · 主规格

- **WHEN** 成员「甲」本次运行内发过一轮，客户端调用 `group.view(甲)`
- **THEN** 返回的快照 `messages` 与该轮实际发出的投影逐字一致（含归属前缀），`windowTokens` 是「甲」自己实例的窗口

### S-e9af05d4ec7020e5.fc8f30cee1d9fbd0 没发过的成员返回空

**群聊 RPC 面** · 主规格

- **WHEN** 成员「乙」加入后还没发过言（或应用已重启），客户端调用 `group.view(乙)`
- **THEN** 返回空结果，界面显示占位，而不是一份用历史拼出来的上下文

### S-e9af05d4ec7020e5.1ddf691542057814 没发过的成员返回空

**群聊 RPC 面** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员乙从未有模型请求且无旧记录缺口，客户端调用 group.view 指定乙
- **THEN** 返回空结果，界面显示占位，而不是一份用历史拼出来的上下文

### S-f3fc8fd7ce5e13bb.6cc99a65876b83b0 取成员视图失败可归因

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端对某成员调用 `group.view` 且读取失败
- **THEN** 返回带成员 id 与原因的错误；界面据此显示“读取失败 + 重试”，不得把失败当成空快照

### S-04ea62923882b4c5.15e4f0b456758efe 失败可归因

**群聊 RPC 面** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端对不存在的组或成员调用群聊方法
- **THEN** 返回带原因与对象 id 的 JSON-RPC 错误

### S-f31d344ddca88cd6.82b44c957716d542 会话列表按 kind 分流且不消失

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在 web 端打开一个组会话
- **THEN** 主区进入组视图（公开时间线 + 右侧成员名单），而左侧会话列表仍然可见、仍可点击其它会话，不会因为打开群聊而消失

### S-0dd913a00c221107.e2e8212d1747be63 打开群聊看到时间线与右侧成员名单

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户打开一个含两个成员的组
- **THEN** 「群聊」标签显示公开时间线，成员「甲」「乙」的名单位于时间线右侧，每张成员卡片带头像、名字、工作状态徽标、占用环与齿轮按钮；页面底部不再有「成员私有分栏」，时间线垂直空间不被它挤占

### S-af4c655f8987b978.bd48450a9c509803 用户消息靠右且头像在右

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在群聊里发一条消息，时间线渲染出来
- **THEN** 该条是绿气泡、整体贴在主列右侧，用户头像位于这一行的最右端；MUST NOT 出现全宽卡片或左侧的名字标签

### S-f1f6a24bf20a3652.a99e462fd94dc4b4 成员消息靠左带头像与名字

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「甲」公开回复一条
- **THEN** 该条贴在主列左侧：头像在最左、名字在气泡上方、气泡在右；头像用「甲」的身份图案（该模板没有上传头像时）

### S-bd0bc46e34f3bb25.e42e8f5500819d99 多成员靠头像与名字区分

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 组里「甲」「乙」两个成员先后发言，且他们所属模板都没有上传头像
- **THEN** 两条消息的头像图案不同（两个成员 id 不同），名字分别是「甲」「乙」；MUST NOT 只靠名字文字区分

### S-47e71f8ef43fce2f.7e32cb76380ae64b 同模板同上传图时靠名字区分

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 组里「甲」「乙」共用同一个有上传头像的模板，两人先后发言
- **THEN** 两人的头像都是那张上传图（相同属预期），两条消息仍靠各自的名字归属清楚、位置一致（都在左列）；MUST NOT 出现"无法判断这条是谁说的"

### S-793cf4b51e5b701b.07ef1b20ea4f0f96 成员头像随模板上传覆盖

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「甲」所属模板设置了 `avatar_path`
- **THEN** 「甲」的气泡与成员卡片都显示该图片（`<img>` 的 `src` 是 `attachment.read` 取回的 data URL，不是文件绝对路径）；把「甲」换到另一个没有头像的模板后，显示回到「甲」的身份图案

### S-8e382497d3ace85f.40c38d260453fea9 头像文件丢失回落身份图案

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员模板的 `avatar_path` 指向的文件已被删除
- **THEN** 该成员的气泡与卡片显示身份图案，`data-avatar-source="identicon"` 可在 DOM 上读到，时间线正常渲染且没有错误横幅

### S-31ecea82d71a0b73.57cceaa356fc1ea2 成员卡片显示工作状态徽标

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 反应链正在让「甲」流式，而「乙」空闲
- **THEN** 「甲」卡片的状态徽标是绿点带脉冲并带可读的「正在反应…」文本，「乙」的是灰点；链结束后两者都变灰点；界面不出现「链在跑但全员空闲」的假象（`runningMemberId` 在成员间隙为 null 时按空闲显示）

### S-9fe4c7a4f4fcc390.ce5969971b10e198 成员卡片占用环只画环

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「甲」有 `group.view` 快照且带 breakdown
- **THEN** 卡片上的环是 donut 描边环（有宽度、中心空心），没有常驻图例与环旁数字，也没有复用完整环的 `context-ring` 标识；悬停或聚焦该环后出现详情浮层，浮层里的「对话 / 窗口 token」与三瓣数字与该成员快照一致，分母是「甲」自己实例的窗口；环的"外径 / 容器边长"比例与成员视图里 120px 的完整环一致（比例差 ≤ 1px）

### S-30930b0e5510f8df.4bf0e885952151d8 紧凑环不抢完整环的标识

**web 组视图** · 主规格

- **WHEN** 一个组里的成员都没有 `group.view` 快照（本次运行内没发过言），页面停在「成员视图」标签
- **THEN** 成员卡片仍显示紧凑环（`member-ring-<id>`）或它的占位，但全页 `context-ring` 的数量为 0——既有「没有快照不画完整环」的判据仍然成立

### S-30930b0e5510f8df.7d98b27103a7695e 紧凑环不抢完整环的标识

**web 组视图** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一个组里的成员都没有 `group.view` 快照（从未发出请求），页面停在「成员视图」标签
- **THEN** 成员卡片仍显示紧凑环（`member-ring-<id>`）或它的占位，但全页 `context-ring` 的数量为 0——既有「没有快照不画完整环」的判据仍然成立

### S-5312562794f4ce2d.474c04b201ac68ce 三段为零仍画轨道环

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 某成员的快照 `ok` 且 breakdown 存在，但三段 token 全为 0
- **THEN** 卡片上仍渲染一圈轨道环（不是空白盒），悬停浮层里的数字为 0 / 窗口值，不把"零占用"画成"没有环"

### S-ff3268e0c8a38525.609b28d76669bbdf 快照缺失时卡片不画空环

**web 组视图** · 主规格

- **WHEN** 成员「乙」本次运行内没发过言（快照 `empty`），或读取失败（`error`），或仍在加载
- **THEN** 卡片显示对应状态的占位并标出该状态，MUST NOT 渲染一个空环把它画成 0 占用

### S-ff3268e0c8a38525.a275dcb364d10de9 快照缺失时卡片不画空环

**web 组视图** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「乙」从未发出请求（快照 `empty`），或读取失败（`error`），或仍在加载
- **THEN** 卡片显示对应状态的占位并标出该状态，MUST NOT 渲染一个空环把它画成 0 占用

### S-0520884d58f76d0a.ebdc152448151ab5 齿轮收纳成员编辑入口

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户看「甲」的成员卡片
- **THEN** 卡面上只有头像、名字、状态徽标、占用环与齿轮按钮；生效工具长列表与思考强度文字不在卡面上；点齿轮可直接移除符合条件的成员，进入编辑后能看到并操作模板下拉、工具子集、提示词追加、思考强度、生效结果、保存与移除

### S-5fabe95ead41151f.3cb07ccf4aa27bc8 在齿轮面板里改工具子集与思考强度

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在「甲」的齿轮面板里把工具子集收紧到只剩一个工具、思考强度改为 high 并保存
- **THEN** 面板里立刻可见新的生效工具与思考强度（保存后不自动收起面板），`group.member.update` 的 payload 带该子集与强度，成员实例按新配置重建

### S-72de24aa95e0d2a7.9c314630f8f81a10 齿轮面板里改模板后头像跟着换

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在「甲」的齿轮面板里把模板从「无头像的模板」换成「有头像的模板」并保存
- **THEN** `group.member.update` 的 payload 带新模板名 `templateName`，重拉后「甲」的头像变为新模板的上传图（该模板确实有上传头像时；模板无上传图时回到「甲」的身份图案）

### S-e4029a6dea174cbe.81c23b752549ab25 已移除成员的卡片

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「甲」已被移除（`removedAt` 非空），用户点它的齿轮
- **THEN** 它的卡片仍显示头像、名字和「（已移除）」，只读面板保留移除前的生效结果，无保存、转让、移除等写入口

### S-5c853361691e377e.701b189786e76857 已移除成员仍可在成员视图查看且保持选中

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一个组里有已移除的成员「甲」，用户在成员视图选中它后又触发一次成员表刷新
- **THEN** 成员选择器仍列出「甲（已移除）」，且「甲」仍是当前选中项；选中它能看到它的历史私有行，不丢行也不因为 `removedAt` 非空自动跳走

### S-ae336da739eb457f.712c2da9a3edcbad 成员视图标签展示选中成员的上下文与占用环

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在「成员视图」标签选择成员「甲」并展开诊断
- **THEN** 页面显示「甲」的私有过程行、`group.view(甲)` 的 `system` / `messages` / `tools` 原始 JSON（可滚可复制）与占用环；环的分母是「甲」自己实例的窗口，不是共享分母或别的成员的窗口

### S-8db84464930629ab.2c7b6a26f8c165e0 快照读取失败不伪装成没发过言

**web 组视图** · 主规格

- **WHEN** 成员「甲」有真实发言，但 `group.view(甲)` 本次请求抛错
- **THEN** 成员视图显示 `member-snapshot-error` 与可点击的「重试」；MUST NOT 显示「本次运行内没发过言」，也 MUST NOT 画空环

### S-8db84464930629ab.05a45d9146a79714 快照读取失败不伪装成没发过言

**web 组视图** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「甲」有真实发言，但 `group.view(甲)` 本次请求抛错
- **THEN** 成员视图显示 `member-snapshot-error` 与可点击的「重试」；MUST NOT 显示「从未发出请求」，也 MUST NOT 画空环

### S-301746e89aa5d7be.eafa266e1c42f7ab 快照空态与加载态可区分

**web 组视图** · 主规格

- **WHEN** 成员「乙」本次运行内确实没发过言，或该成员快照仍在加载
- **THEN** 没发过言时显示 `member-no-snapshot` 占位；加载中显示 `member-snapshot-loading`；两者都不显示成对方的文案

### S-301746e89aa5d7be.197ad6c27ce16471 快照空态与加载态可区分

**web 组视图** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员「乙」从未发出请求，或该成员快照仍在加载
- **THEN** 从未发出请求时显示 `member-no-snapshot` 占位；加载中显示 `member-snapshot-loading`；两者都不显示成对方的文案

### S-c03c6e661bc2bfba.c90890532313c975 没发过言的成员显示占位

**web 组视图** · 主规格

- **WHEN** 某个成员还没发过言（或应用重启后），用户在该成员视图里选中它
- **THEN** 真实上下文区域显示显式占位、环不渲染（与既有“没有快照不画环”一致），不把空数据画成 0

### S-c80e82245c3d3ee5.cc01af96c257f2bb 底部分栏不再挤占主聊天

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户打开一个有多个成员的群聊
- **THEN** 页面不存在底部「成员私有分栏」容器；公开时间线一直延伸到发送区上方，成员私有内容只在「成员视图」标签内出现

### S-5ffb30bc2f785d62.f25f997d28652cab 双标签切换不改会话列表与状态

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在「群聊」与「成员视图」之间来回切换
- **THEN** 主区显示对应标签的内容，左侧会话列表与当前选中的群会话保持不变，不重新拉取会话列表、不丢失标签页外的链状态、草稿与时间线滚动位置

### S-cbe6c5df04689ab4.ce89c7ebe156bb70 私有行空态与加载更早

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 选中成员的私有行只存在于更早的消息页，当前页没有
- **THEN** 成员视图显示「本次已加载页里没有私有行」与「加载更早的消息」；点击后取回更早页，该成员的私有行出现在成员视图里

### S-21b01dca78dc89f9.bc17e1099f1f74ef 未知作者私有行有去处

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 当前页出现一条 `visibility = private-to-author`、但 `author` 不在 `group.list` 成员表里的行
- **THEN** 成员视图的「未知作者（数据异常）」只读横幅列出该行（或至少它的行数），该行不被静默丢弃，也不被伪造成一个正常成员

### S-7a04f1ddbf0e11e8.9065491c6dd1ab5d breakdown 缺失不画空环

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 某个成员有快照但 `breakdown` 为 `null`
- **THEN** 成员视图显示 `member-no-breakdown` 的显式说明，且不渲染 `context-ring`，不把缺失数据画成 0

### S-f68e2a00ca92b27b.ba27164f319db0e2 窄屏成员名单收起为抽屉且流式成员名可见

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 浏览器宽度低于既有 `xl` 断点，用户打开一个群聊，且链正在让「甲」流式
- **THEN** 成员名单默认收起，头部出现「成员」按钮；`reaction-active` 文案包含正在流式的成员名「甲」；点开「成员」后成员名单以右侧抽屉出现，关闭后消失；双标签与发送区仍可用，页面没有横向溢出，会话列表仍可见

### S-ab92f6a58a661630.ee21c24826f26ad1 抽屉背景不盖住头部标签

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 720px 打开成员抽屉，然后点头部「成员视图」标签
- **THEN** 点击按真实命中生效（不是落到背景），标签切到「成员视图」、抽屉关闭；再点「群聊」时抽屉仍关闭

### S-c34074db46ac14bc.9dcf5b1fbe5d06b2 抽屉跨断点可收

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在 720px 打开成员抽屉，然后把视口拉宽到 1280px，再缩回 720px
- **THEN** 拉宽后成员名单变为静态右列，背景/关闭按钮/「成员」切换按钮不可见，不残留 absolute 浮层；缩回窄屏时抽屉保持关闭

### S-7fc0485050c5cd73.e98db4eb17be7533 抽屉可访问

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户打开成员抽屉后按 Escape，或检查抽屉语义
- **THEN** Escape 关闭抽屉，焦点回到「成员」按钮；抽屉有 `role="dialog"` 与 `aria-modal`，监听器在卸载/换群后不累积

### S-2a05d80f0a6de6c8.168fd8e6600a4f6e 成员视图标签下成员按钮不空转

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户切到「成员视图」标签
- **THEN** 群聊头部的「成员」切换按钮不存在或不可用，`aria-expanded` 不谎报抽屉已开；再切回「群聊」时抽屉是关闭的

### S-2306031259e871dd.5ca5a181ddf0f41e 成员视图与名单滚动位置恢复

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户把成员视图或成员名单滚到中段（容器确实可滚，`scrollHeight > clientHeight` 且 `scrollTop > 0`），然后切标签或开关抽屉再回来
- **THEN** 对应容器的 `scrollTop` 恢复到离开时的位置，不被重置到顶部；切换成员不作为该判据

### S-869d09a2ff726c0a.ad2f91b2c91ad0bd 换群不重放旧链提示

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** A 组链结束并显示过提示，用户切到 B 组再切回 A 组；等 A 的 `group.chain` 响应与两帧渲染后再断言
- **THEN** A 的旧提示不再重放；A 组视图挂载后新的链结束仍显示提示；不承诺离开期间结束的链在回来时补提示，换群也不依赖 `key` 重建

### S-54a3d2248eaa7ec2.3ec7e31a109e8408 群聊数据未就绪显示占位

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户从一个群聊切到另一个群聊，新群的 `group.list` / 消息尚未返回
- **THEN** 主区显示群聊加载占位，不显示上一个群的标题、成员或消息；数据到达后再显示新群内容

### S-4b4b17d8e24d8b2a.1764665f3deb8431 群聊重载失败保留已加载内容

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 群聊已成功显示时间线与成员，随后一次 `onReload`（例如切开关后的重拉）的 `group.list` / `message.query` 失败
- **THEN** 时间线、成员、游标与快照仍保留，页面显示错误条，不退回 `group-loading`；链状态与流式成员清空，取消按钮不被旧链误启用；只有首屏首次失败才占位

### S-da782c459a974546.a0062e01cd67219e 成员视图里链结束的提示有未读标记

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户停留在「成员视图」标签，链以 `round_cap` 或 `forced_pass` / `forced_empty` 结束
- **THEN** 「群聊」标签显示未读点（`data-unread="true"`）；切回群聊后看到对应提示，提示不再隐藏在隐藏面板里

### S-61ac3596e431eb0b.bf360454bd41d145 建组/加成员/编辑覆盖层/点名发送都可在界面上完成

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户从组视图建组、加两个成员、点开其中一个成员卡片的齿轮把它的工具子集收紧、点名该成员发言
- **THEN** 四件事都经 `group.*` RPC 完成，齿轮面板里显示该成员的生效工具清单与已发出的发言

### S-de1ac2540b42e19c.64f239ea94300341 新建组默认开启自发反应

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户新建一个组并进入组视图
- **THEN** `group.list` 返回的 `reactionsEnabled` 为 `true`，单人直答隐藏不生效的反应控件，适用的多人群显示实际值

### S-e2cc922fe86eb9c1.7d76502d51a8c4f3 切换自发反应开关

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户在支持自动反应的多人群设置里关闭「自发反应」开关
- **THEN** 界面发出 `group.update`（参数 `reactionsEnabled` 为 `false`），重拉后开关显示关闭

### S-3d0b7d15433c8e11.008b8aa52da70883 修改轮数上限

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户展开高级设置，在「反应轮数上限」输入框里填 6 并保存，随后清空再保存
- **THEN** 第一次 `group.update` 的 payload 带 `maxRounds = 6`；第二次带 `maxRounds = null`（恢复默认）；重拉后输入框分别显示 6 与默认值占位

### S-8d5e9be1fc183fda.96a69f7e4a8e4366 开关开启时不选发言人即可发送

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 当前群允许自动路由且自发反应开启，用户不选发言人、只输入一条消息并发送
- **THEN** `group.send` 的 payload 里没有 `speaker`（或为空）；界面在收到 `started` 后立即解除“发送中”，时间线随后逐个出现成员的公开回复

### S-a9520fc2c745bfe8.0cdb3e51dbd2ad96 发送态在 started 后解除

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端发一条会触发多轮反应的消息，链尚未结束
- **THEN** 收到 `status = started` 后界面不再显示“发送中”；链活动指示与取消按钮仍可用（由 `group.chain` / 事件 / `busy` 驱动）

### S-af17239dc23065ce.3ffd5047e9227a19 链运行中发送按钮仍可用

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 链正在跑，用户输入一条新消息并点发送
- **THEN** 发送按钮不因链在跑被禁用/拦截；`group.send` 返回 `started`，新用户消息写入并出现在时间线，执行器吸收它

### S-1c3da3752303c47b.53a890a145adcd73 不再有发送未开始的 busy 提示

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端在链运行中发送
- **THEN** 界面不显示「发送未开始 / 组忙」之类的拒绝提示；只有参数/上下文错误（如关闭态无 speaker 且无 @）才显示可归因错误

### S-667fb546ad21bae5.2c9d3d26965b7a51 反应链逐步展开

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 一条用户消息触发反应链，成员依次公开回复并分别调用工具
- **THEN** 时间线逐条新增公开回复，每个成员的私有工具行在其成员视图数据里可见；链进行中页面显示活动指示与正在流式的成员名（该成员的卡片状态徽标是运行中，DOM 里有可读的「正在反应…」文本，头部也有名字）

### S-254ff29f0c55e3b2.b45e889340eed368 达到轮数上限的提示

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 链以 `stopReason = round_cap` 结束
- **THEN** 页面显示「已达轮数上限」提示；链状态与 `group.chain` 一致，后续点名仍可发送

### S-43658c959cc768c5.40e6fe99df998629 取消停链

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 反应链进行中用户点「取消」
- **THEN** 界面发出 `agent.cancel`（组会话 id），链停止，不再出现新的公开回复

### S-a2c61d5de3d9545a.c02d162ae2a8b72a 断线重连后仍能取消

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 反应链进行中 WS 断线重连，本地发送状态已丢失
- **THEN** 重拉 `group.chain` 得到 `status = running`（或 `group.list` 的 `busy = true`），「取消」按钮仍可用；点击发出 `agent.cancel` 并停链

### S-d736a31029821f49.461f29ce91e9754d 关闭态含 @ 时空发言人可发送

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 自发反应关闭，用户不选发言人、输入一条含 `@乙` 的文本并发送
- **THEN** 前端放行该发送（不因缺 speaker 本地拦截），核心按 `@mention` 只跑「乙」；若核心判定 `@` 无效则返回可归因错误

### S-55f270ef3dfe51c8.af86cc908d120bcf 被点名者不回应只提示本次结果

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 链结束后 `group.chain` 的 `steps` 里有 `forced_pass` / `forced_empty`
- **THEN** 页面显示可归因提示，且不新增任何公开行；刷新页面后该提示不再出现（历史里没有它）

### S-3a31d845c38f55d6.2b5578f817e16634 每成员占用环各用自己窗口

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 「甲」与「乙」的模型窗口分别是 1000000 与 200000
- **THEN** 在成员视图分别选中两人时，两个环的分母分别是各自实例的窗口（`member-window` 分别显示 1000000 / 200000），各按自己的 breakdown 绘制，不共用一个分母；成员卡片上的紧凑环同样各用自己窗口

### S-2ba2170db4a48ea3.263e05a6d75ac19e 事件按 payload 归位

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 两个成员先后发言
- **THEN** 每个成员的流式/工具/消息事件按 `memberId` 落到该成员的成员视图数据，公开回复按 `groupId` 落到时间线（e2e 断言 payload 字段，不只看 DOM 选中的成员）

### S-c9c11c2422ac87df.fd2f9532490f23da 加载页内的行都有归属去处

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 客户端加载一页消息
- **THEN** 每条行都能按 `author` / `visibility` 落到公开时间线或某个成员的成员视图数据（含已移除成员）；不在成员表的私有行落到只读「未知作者」横幅，不丢行、不重复显示

### S-1d1444b075a01519.6bd55af430f5f5b0 手机上查看群资料

**web 组视图** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户点群名，再点成员区的加号
- **THEN** 群资料页依次展示群工作路径、群公告和成员，现有添加成员对话框可操作；关闭对话框仍在群资料页，继续返回回到同一群聊

### S-02af262d5fb609d2.f74e9008c367d32a B 的视图不含 A 的标记

**隐私硬边界** · 主规格

- **WHEN** A 的私有工具轮里带独特标记，B 的视图被装配
- **THEN** B 的请求 messages 里搜不到该标记

### S-5fe001dd7aca6c11.9460eb1b338cad2d B 的快照不含 A 的标记

**隐私硬边界** · 主规格

- **WHEN** B 发言后读取它的真实上下文快照 `toRawJson`
- **THEN** 该 JSON 里搜不到 A 的标记

### S-59c0b63eee586d1a.7fd0dd7da6b70af2 B 的摘要输入通道不含 A 的标记

**隐私硬边界** · 主规格

- **WHEN** B 的视图已触发一次摘要，A 的私有工具轮带独特标记
- **THEN** B 这次摘要请求实际收到的输入（被折叠文本 + 参考上下文块）里搜不到该标记（参考块漏掉成员作用域时此用例必须变红）

### S-47bbc90ead24747f.58df9646de37843b A 自己的视图里标记仍然存在

**隐私硬边界** · 主规格

- **WHEN** 装配 A 自己的视图
- **THEN** 该标记出现在 A 的请求里（证明标记确实被写入，而不是"两边都丢"也能过）

### S-cf3f31c94918ce2c.22ddeff6e4c53587 装配不触发全量查询

**成员视图按需装配与规模前置** · 主规格

- **WHEN** 用一个"被要求全量读取整条会话就抛错"的消息仓库注入成员视图装配
- **THEN** 装配成功完成（证明它按 seq 区间读，没有走全量查询）

### S-a373329c06481b47.a90abc5c532993bb 阈值随成员窗口派生

**成员视图按需装配与规模前置** · 主规格

- **WHEN** 同一段历史分别由 1M 窗口与 200k 窗口的成员视图压缩
- **THEN** 两者派生出不同的 `T`，折叠批次数随窗口变化（不是写死的批数）

### S-cd60e9c18eff2c93.81292bab184bc67e 公开解析结果跨成员复用

**成员视图按需装配与规模前置** · 主规格

- **WHEN** 两个成员的视图都包含同一条公开消息
- **THEN** 该行的解析只发生一次（用计数观察，公共缓存命中；两个视图各自的结果仍正确）

### S-a58e4166581ad204.e3d781d28ee23295 缓存不随会话全长增长

**成员视图按需装配与规模前置** · 主规格

- **WHEN** 一个长会话里大部分行已被该成员摘要覆盖、早已离开驻留视图
- **THEN** 解析缓存的条目数只与当前驻留视图的 seq 并集相当，不随原文总行数增长

### S-f6059276d917bbac.3615eaba9d889b9a 不引入无出处魔数

**成员视图按需装配与规模前置** · 主规格

- **WHEN** 审阅实现里的缓存容量与批大小
- **THEN** 每个数字都能指到四类出处之一，或对应一个在配置文档里登记的配置键；否则该实现不合格

### S-a1245193aa1a1c81.c21ed436cbb06537 新建组默认开启

**自发反应开关与默认值** · 主规格

- **WHEN** 客户端调用 `group.create` 且不带 `reactionsEnabled`
- **THEN** 新组行的 `reactions_enabled` 为 1，`group.list` 返回 `reactionsEnabled = true`

### S-bb3098b1b8f8e93c.a863665203ba2f9c 关闭后是安静态

**自发反应开关与默认值** · 主规格

- **WHEN** 客户端调用 `group.update` 把某组改为 `reactionsEnabled = false`，随后带文本发送但不点名
- **THEN** 该发送被拒绝（`no_speaker`），不触发任何反应轮；重读 `group.list` 仍是 `false`

### S-74f58fb58bbeae53.405fab363b4aa3b0 旧组升级后是安静态

**自发反应开关与默认值** · 主规格

- **WHEN** 一个 v9 数据库里的既有组升级到 v10 后被 `group.list` 读出
- **THEN** 该组 `reactionsEnabled = false`，旧点名行为不变

### S-dee92d79d0fc2972.f158eee64e3805f6 开关不是 config.json 键

**自发反应开关与默认值** · 主规格

- **WHEN** 审阅配置文档与配置解析路径
- **THEN** 不存在 `reactions_enabled` / `reactionsEnabled` 配置键；它只出现在 `sessions` 列、RPC 参数/结果与组视图里

### S-d5156d8251019d1c.8f536dc41220e055 链运行中改开关被拒

**自发反应开关与默认值** · 主规格

- **WHEN** 反应链正在运行，客户端调用 `group.update` 改 `reactionsEnabled`
- **THEN** 返回可归因 busy，开关值不变，链继续

### S-0f2922fb873f4710.d5805477fc03a270 新建组上限为空时使用默认

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 新建组的 `max_reaction_rounds` 为 NULL，链开始运行
- **THEN** 该链使用产品默认上限（100）；`group.list` 的 `maxRounds` 为 null，界面显示默认 100

### S-f787d6347dd13953.e321c3f695da2792 设置上限后链在达到上限时停（串行模式）

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 串行组把 `maxRounds` 设为 3，链连续每轮都有人回复
- **THEN** 第 3 个反应轮后链以 `stopReason = round_cap` 结束；第 4 轮不开始，不返回错误

### S-7ed5725c70b3bef3.56ce336f0e9ed6bb 留空恢复默认

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 客户端把 `maxRounds` 更新为 `null`
- **THEN** 库里 `max_reaction_rounds` 为 NULL，下一次链使用产品默认 100，`group.list` 读回 null

### S-a40f88398d3c1e9b.bad30e542eb433f7 非法上限被拒

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 客户端把 `maxRounds` 设为 0、51、负数或非整数
- **THEN** 返回 `-32602`，组设置不变，链仍按原值运行

### S-da3998e981dc2fa2.d94386b814138ebb 上限不是 config.json 键

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 审阅 `configuration.md`、`group-chat.md` 与配置解析路径
- **THEN** 文档写明 `max_reaction_rounds` / `maxRounds` 是组设置（`sessions` 列），不是 `config.json` 键；配置表里没有它

### S-dd2473598b259b16.9c2f623c064bd390 界面上改上限

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 用户在高级设置选择自定义后于「反应轮数上限」输入框填 6 并保存
- **THEN** 界面发出 `group.update`，payload 的 `maxRounds` 为 6；重拉后输入框显示 6

### S-4e2f6fcbe4661db4.ab24e31888391c18 不因失焦写入

**反应轮数上限可配置（每组）** · 主规格

- **WHEN** 用户输入 0、101 或小数，或输入 51 后移开焦点
- **THEN** 无效值就地提示，失焦不写。显式保存 51 或 100 时核心接受并按原值读回，不截断为 50

### S-cb1b58ded5d3a69f.67a40ff63377f7f2 用户消息触发反应轮

**公开消息触发反应轮** · 主规格

- **WHEN** 自发反应开启，用户发一条消息（不点名）
- **THEN** 组内可反应成员各跑一轮（串行组按序、并行组空闲即起跑），各自产生一条公开回复或 PASS

### S-4e2740fc251e9f84.308afdc75bb6e085 成员公开回复触发下一轮（串行模式）

**公开消息触发反应轮** · 主规格

- **WHEN** 串行组里成员「甲」产生一条公开回复，且后面还有可反应成员
- **THEN** 后跑成员在**同一轮**的视图里已经能看到「甲 说：…」并据此反应；这一轮结束后触发取轮末最后一条公开消息的 seq，继续下一轮

### S-0f85802339921711.3f62f1ab194d30e5 轮末最后一条决定下一触发（串行模式）

**公开消息触发反应轮** · 主规格

- **WHEN** 串行组同一轮里「甲」先公开回复、「乙」后公开回复
- **THEN** 「乙」的视图包含「甲 说：…」；下一轮触发是「乙」那条回复的 seq（不是甲、乙各再起一轮）

### S-81934f934789f5f6.c3770d35d808f479 作者不反应自己

**公开消息触发反应轮** · 主规格

- **WHEN** 触发公开消息的作者是「甲」
- **THEN** 「甲」不在这一批的可反应成员里，不产生对自己消息的反应轮

### S-fed06b5a345a57ff.8610a79c455a9e49 已移除成员不反应

**公开消息触发反应轮** · 主规格

- **WHEN** 组里有已移除成员「甲」，一条公开消息触发反应轮
- **THEN** 「甲」不被选中、不产生消息行

### S-39f58ea2b888e126.19ecced08f0c7c5c 串行可见性（串行模式）

**公开消息触发反应轮** · 主规格

- **WHEN** 串行组同一轮里「乙」先于「丙」反应，且「乙」公开回复了一条评价
- **THEN** 「丙」这一轮的视图（实际请求的 messages）里包含「乙 说：…」那条评价

### S-7c62b5629f1e8f1d.a4bf01aa4f845cb1 没有可反应成员时直接结束

**公开消息触发反应轮** · 主规格

- **WHEN** 组里只剩消息作者自己（或其他成员都已移除），一条公开消息触发反应轮
- **THEN** 链立即结束：`group.chain` 为 `completed`、`steps = []`、`rounds = 0`、`stopReason = no_members`；`group.send` 只返回 `started`，不返回错误、不写占位消息

### S-43415377ab09d5b8.32df4943a48313ff 链中新加入的成员不加入当前链

**公开消息触发反应轮** · 主规格

- **WHEN** 一条反应链运行中，用户新加了一个成员
- **THEN** 当前链的步骤里不出现该新成员；它从下一次公开消息触发起才参与

### S-ffa4d0d5a2c2f8ef.2861588282909632 错误行不触发下一轮（串行模式）

**公开消息触发反应轮** · 主规格

- **WHEN** 串行组某个成员的反应轮硬失败，Agent 写入一条公开的 `Error: …` 行
- **THEN** 链中止，不再有成员针对这条错误行反应；`group.send` 结果为 failed 并带错误

### S-36f04da67ab0b135.00d52463f5dcd900 没有错误行的失败也中止链（串行模式）

**公开消息触发反应轮** · 主规格

- **WHEN** 串行组某个成员的反应轮硬失败但没有写任何公开错误行（例如未预期异常 / 工具轮上限）
- **THEN** 链同样中止，`group.send` 为 failed 并带该成员的 `memberId` 与错误；后续成员不再运行

### S-304e898a644927b2.194b05d7daf86f48 speaker 回复或 PASS 都让 mention 在首轮强制

**公开消息触发反应轮** · 主规格

- **WHEN** 自发反应开启，点名「甲」且用户文本里 `@乙`；甲产生公开回复，或甲 `group_react {pass:true}`/空 `message`
- **THEN** 两种情况下「乙」都在首个反应批次被强制（source=`mention`），且必须给出公开回复（status=`replied`、有 publicSeq）

### S-2651bd57dd98689d.58d592af342afda1 pass=true 吞掉元话术

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 某成员的反应轮调用 `group_react {pass: true, message: "我这回合不发言，等其它模型"}`
- **THEN** 不写公开消息行、不发 `assistant.message`，步状态为 `passed`；该元话术不出现在时间线

### S-54e722bd279cefb5.6ae655dacc360866 pass=false 公开 message 内容

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 某成员调用 `group_react {pass: false, message: "我同意，但路径应改成 lib/b"}`
- **THEN** 公开行内容为该 `message` 字段，步状态为 `replied`；模型正文里的其它解释不进入公开行

### S-7fdf0bd3bdd8ac89.a98f269f574dec44 正文说“我 PASS”但 pass=true

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 模型正文写「我选择 PASS，等大家」，但 `group_react.pass = true`
- **THEN** 以结构化标记为准：沉默，不写公开行；文本叙述被忽略

### S-9b7c3421c7ce68ff.5d32f7b8ee560a2c pass=false 但 message 为空

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 成员调用 `group_react {pass: false, message: ""}`
- **THEN** 不写公开行；自愿轮记 `empty`，强制轮记 `forced_empty`

### S-10eb0de03b41fd72.f642a67b9906dbb8 强制轮 pass=true 记 forced_pass

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 开启态 speaker 强制轮或 `@mention` 强制轮调用 `group_react {pass: true, ...}`
- **THEN** 不写公开行，步状态为 `forced_pass`（可归因失败）；`group.chain` 可观察，SHALL NOT 发 `turn.failed`

### S-d00872dd3fea3faf.c77c1b2b943130c5 前四次交卷非法后纠正成功

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 成员反应轮连续 4 次返回非法 `group_react`，第 5 次返回合法 `pass/message`
- **THEN** 前四次逐一返回对应 id 的 is_error 结果，第五次合法交卷正常收尾且只提交一次

### S-260d773b9cb0f443.6ba3098cb94bd3df group_react 纯文本轮收到一句话提醒

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 成员反应轮只回正文、没有调用任何工具，且仍有未完成的显式答复义务
- **THEN** 在预算内追加一句私有提醒「请以 group_react 收尾。」；预算耗尽时停止自动请求，按步骤范围报告暂停

### S-70c63c2db14a4317.ac7ee3c6054ec6fb 错误返回值不泄漏元话术

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 模型首次只写「我这回合不发言」而没有调用 `group_react`，随后调用 `pass=true`
- **THEN** 不写公开行；首次的元话术与 `pass=true` 的 `message` 都不出现在时间线；提醒与错误返回值也不落库

### S-71792a46d290610d.c64eba3a2dcf03e5 结构化 PASS 的私有工具轮仍落库

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 某成员先调用一次普通工具（产生私有行）后调用 `group_react {pass: true}`
- **THEN** 私有工具行仍在库中（`private-to-author`、作者为该成员），只是没有公开行；`group_react` 本身不写 tool 行

### S-9d2e2889cbe92cba.7f34f311ad2e0c51 反应轮正文里的 [PASS] 不是哨兵

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 某成员正文写 `[PASS]` 但调用的是 `group_react {pass: false, message: "..."}`
- **THEN** 按 `pass=false` 公开 `message`；正文里的 `[PASS]` 不触发沉默，也不进入公开行

### S-6546a12b1aa2e2a1.d0c220c9469a9174 关闭态纯 speaker 的 [PASS] 是普通正文

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 自发反应关闭，用户点名「甲」且文本里没有 `@mention`；「甲」的输出恰为 `[PASS]`
- **THEN** 不注入 `group_react`、不做结构化判定，该文本按旧行为作为普通公开回复落行并可见

### S-785175871716bce0.321f54c47cfa1e41 普通轮的空白正文保持旧行为

**反应轮与结构化 PASS 标记（group_react 工具）** · 主规格

- **WHEN** 单会话轮或关闭态纯 speaker 轮的最终内容是纯空白
- **THEN** 走既有 `isNotEmpty` 路径，行为与本 change 前逐字一致（反应轮的结构化口径不扩散到普通轮）

### S-86aaaca1126bb2dc.c2d392ff1ca82540 单人群收到普通问题

**反应提示词常量** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 单人群没有待办，未启用图片、视频或跨群工具
- **THEN** 实际出站请求不含多人分工、抢答礼仪、无关媒体示例、空任务列表或多处重复的收尾手册。模板、公告及用户请求不被截断

### S-6f4b106fbc08548e.87a3e12a97994bf1 需要协作时

**反应提示词常量** · 主规格

- **WHEN** 成员从自愿接话切换到点名必答，或出现有效的派工与退回
- **THEN** 当次请求呈现当前义务、可见来源和必要的交接事实。自愿者无新增内容可静默，必答者不因精简丢失目标。普通轮不注入无关反应说明

### S-6f4b106fbc08548e.e71037083e3499d3 需要协作时

**反应提示词常量** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 成员从自愿接话切换到点名必答，或出现有效的派工与再次邀请
- **THEN** 当次请求呈现当前义务、可见来源和必要的交接事实。自愿者无新增内容可静默，必答者不因精简丢失目标。普通轮不注入无关反应说明

### S-f7568ecccc56831c.465f9f8ba8893f2f 自愿接话与公开内容

**反应提示词常量** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 自愿接话的成员选择不发言或提交公开答复
- **THEN** 沉默不记为失败，不代发沉默说明。公开答复只展示实际交付的正文和获准附件，不自动附加调度说明、工具参数或工作路径

### S-08354a12df31470f.82dea2bb223a5334 全 PASS 自然停

**反应链的收敛与生命周期** · 主规格

- **WHEN** 一条触发让所有可反应成员都调用 `group_react {pass: true}`（没有新公开消息）
- **THEN** 链在后续规划时因没有可反应成员而结束，不再发出新的模型请求；`group.chain` 的 `status = completed`、`stopReason = all_passed`，`rounds` 不再增长

### S-fd7b72eae08a0505.b70fa043264dcad8 同一条不重复反应

**反应链的收敛与生命周期** · 主规格

- **WHEN** 成员「甲」已经对公开消息 `seq = N` 反应过（无论回复还是 PASS），该消息仍是当前触发
- **THEN** 「甲」不会被再次选中去反应同一条消息

### S-f7ca39e5dbc08472.81409f54e05a02b2 达到每组轮数上限优雅停（串行模式）

**反应链的收敛与生命周期** · 主规格

- **WHEN** 串行组 `maxRounds = 2`，链连续两轮都有成员公开回复且仍有人可反应、队列里没有新的用户消息
- **THEN** 第三轮开始前链以 `stopReason = round_cap` 结束（`status = completed`），不是报错；`group.chain.completed` 带该 `stopReason`，后续点名仍可发送

### S-1d20524b9b52f24c.e4a8311717b0a3ed 新用户消息重置上限预算

**反应链的收敛与生命周期** · 主规格

- **WHEN** 某组 `maxRounds = 2`，链已消耗 2 轮预算，用户又发一条新消息
- **THEN** 该消息被接受并写入；执行器吸收它，`group.chain.rounds` 重置为 0，这条新触发重新获得 2 轮自主反应预算（不是直接 `round_cap`）

### S-a4e928f4c18fdbf1.69b4cc8f2be9d534 定向轮不受轮数上限影响

**反应链的收敛与生命周期** · 主规格

- **WHEN** 某组 `maxRounds = 1`，客户端点名一个成员发言
- **THEN** 定向轮照常执行（source=`speaker`），不被上限拦截；上限只约束之后的反应轮

### S-399aadb784a3848d.28e8491f06b1ae6b 上限是组设置不是配置键

**反应链的收敛与生命周期** · 主规格

- **WHEN** 审阅 `Session`/`sessions` 表、`group.update` 与 `configuration.md`
- **THEN** `maxRounds` / `max_reaction_rounds` 是组设置（`sessions` 列），不是 `config.json` 键；链读取的是该组的值，`NULL` 时用产品默认 100

### S-e56ea36e8a55f5af.a8dfe353d69c9b34 链结束事件

**反应链的收敛与生命周期** · 主规格

- **WHEN** 一条异步链进入任意终态
- **THEN** 客户端收到一条 `group.chain.completed` 的 `agent.event`，payload 带 `groupId` / `status` / `stopReason` / `rounds` / `triggerSeq`

### S-4969ddf4723bdb5f.75dbba760499eb1c 链运行中发送被接受

**反应链的收敛与生命周期** · 主规格

- **WHEN** 反应链正在运行，客户端再次调用 `group.send`（带文本）
- **THEN** 返回 `started`、写入这条用户消息（不返回 busy）；执行器吸收它，`group.chain` 的 `triggerSeq` 更新、`rounds` 重置，后续反应能看到这条消息

### S-09b608c1d4b0ab58.8e64ac003b513097 取消停整条链

**反应链的收敛与生命周期** · 主规格

- **WHEN** 反应链运行中客户端对组会话调用 `agent.cancel`
- **THEN** 当前成员被取消、链停止（不再有后续成员运行；并行组全部在途成员一并取消），回包带 `reactionChainStopped: true` 与（若有）当前成员的 `memberId`；链状态 `cancelled`

### S-5ecae6b362281201.7ca5ed3a157985bd 取消链中排队成员

**反应链的收敛与生命周期** · 主规格

- **WHEN** 反应链运行中，客户端带 `memberId` 取消一个**尚未轮到**的成员
- **THEN** 整条链停止（后续成员不再开始），回包带 `cancelled: false`、`reactionChainStopped: true` 与该 `memberId`；不谎报该成员被取消

### S-bd7ce16b0b873199.47da0f3282d21f4b 取消链外未运行成员

**反应链的收敛与生命周期** · 主规格

- **WHEN** 反应链运行中，客户端带 `memberId` 取消一个既不在链里、也没有在运行的成员
- **THEN** 返回可归因「该成员当前没有在运行」结果；链继续运行（不冒领停链）

### S-7650c5058f926d33.94ed1f258a024be3 链中移除成员先停链

**反应链的收敛与生命周期** · 主规格

- **WHEN** 反应链正在运行，客户端移除一个成员
- **THEN** 链先停止，再做软删；不会在成员被销毁后继续调用它的实例

### S-23ccfdaf6fb202db.716a59c8cc43cae2 成员失败中止链（串行模式）

**反应链的收敛与生命周期** · 主规格

- **WHEN** 串行组反应链里某个成员轮硬失败（例如 provider 报错）
- **THEN** 链中止，后续成员不再运行；`group.chain` 的 `status = failed`、`stopReason = failed`，失败步骤带该成员的 `memberId` 与错误

### S-3b97498ff3501c2f.0e6a41d7d1de8116 无错误行的失败也中止链（串行模式）

**反应链的收敛与生命周期** · 主规格

- **WHEN** 串行组某个成员轮硬失败但没有写公开错误行（未预期异常 / 工具轮上限等路径）
- **THEN** 链同样中止，`group.chain` 与 `turn.failed` 可归因（带 memberId 与 error），后续成员不再运行

### S-b6cf65060f2e98da.7d3297d8e67ef198 不并行运行成员（串行模式）

**反应链的收敛与生命周期** · 主规格

- **WHEN** 串行组一条反应链连续跑多个成员
- **THEN** 同一时刻至多一个成员处于流式运行（用 `agent.streaming` 事件或实例状态观察）

### S-8e0667970b2f4b7b.486b5394962579e7 @B 强制 B 回应

**@ 点名定向响应** · 主规格

- **WHEN** 自发反应开启，用户发「@乙 你怎么看？」且其它成员都 PASS
- **THEN** 「乙」的 step 满足 `source = mention`、`status = replied`、`publicSeq` 非空，且 `steps` 里没有 `forced_pass` / `forced_empty`；其公开回复进入时间线

### S-0d52f1b5d4c09a95.fe5544ae193b7f01 @B @C 按出现顺序

**@ 点名定向响应** · 主规格

- **WHEN** 用户消息里先 `@乙` 后 `@丙`
- **THEN** 首个反应轮里「乙」排在「丙」前面（步骤顺序可观察），两者都被强制

### S-f0fac8c9d524055a.24c8191fe7b19f41 最长名字优先

**@ 点名定向响应** · 主规格

- **WHEN** 组里同时有「甲」与「甲二」，用户写 `@甲二`
- **THEN** 解析成「甲二」的成员 id，而不是「甲」

### S-a2a2045065f9f0ee.1a70f0b2da854ecf 未匹配的 @ 留在原文

**@ 点名定向响应** · 主规格

- **WHEN** 用户写 `@不存在的人 你好`
- **THEN** 消息照常写入，正文保留 `@不存在的人 你好`，不返回错误、不产生强制成员

### S-70e9d21832a9320c.33b9c79cda8696a2 关闭态 @mention 仍生效

**@ 点名定向响应** · 主规格

- **WHEN** 自发反应关闭，用户带文本发送、不点为发言者但 `@乙`
- **THEN** 「乙」跑一轮强制响应（source=`mention`），不触发反应链；其它未被点名的成员不产生消息

### S-7f7782984b9d0557.5dc2468ca692282f speaker 与 @mention 都跑

**@ 点名定向响应** · 主规格

- **WHEN** 自发反应开启，客户端点名「甲」且用户文本里 `@乙`；甲产生公开回复，或甲 `group_react {pass:true}`/空 `message`
- **THEN** 「甲」先跑（source=`speaker`），随后「乙」在首个反应轮被强制（source=`mention`）；两种情况下「乙」都必须 `status = replied` 且有 `publicSeq`

### S-6c0b987773220aa4.44175a04f41f2a9b 关闭态 speaker 与 @mention 都跑

**@ 点名定向响应** · 主规格

- **WHEN** 自发反应关闭，客户端点名「甲」且用户文本里 `@乙`
- **THEN** 「甲」先跑普通轮（source=`speaker`），随后「乙」跑强制轮（source=`mention`）；`steps` 两步都可观察

### S-d3f24021832c7e1e.7121971c4c6d7b3e 重启后存量群成员轮可反应

**群上下文跨核心重启存活** · 主规格

- **WHEN** 建群（reactionsEnabled 开启）并加成员、发一条消息确认能反应；随后**同一数据库**重建 sidecar / 核心实例（模拟重启，内存上下文丢失），对同一存量群再发一条消息
- **THEN** 成员轮成功反应：链 `status=='completed'` 且步 `replied`/`publicSeq` 非空（不以「非 steps=0」判——失败步也让 steps>0），不报 `unknown_context`

### S-97c8b1559763b090.fa80306f62f1f901 同进程幂等重注册不覆盖已有工作区（回归守卫）

**群上下文跨核心重启存活** · 主规格

- **WHEN** 群上下文仍在（同进程，未重启），再次触发 `ensureGroupContext`
- **THEN** `created:false`，该群已有工作区不被覆盖（读 `getWorkspace` 验证）

### S-7efd615e6b3b9736.6dddc3912fe7eb5b 重启后自定义工作区保留

**群上下文跨核心重启存活** · 主规格

- **WHEN** 某群经 `group.create` / `group.setWorkspace` 设了自定义工作区，核心重启后触发该群成员轮
- **THEN** 组上下文的工作区等于该持久化目录（读 `getWorkspace`，不是 `ConfigService.homeDir`），成员轮仍可反应、不报 `unknown_context`；成员继承到同一目录

### S-fc4a96ab045c033a.2cc8b831507f5b95 新建群与单会话不受影响（回归守卫）

**群上下文跨核心重启存活** · 主规格

- **WHEN** 重启后新建群发消息，或打开存量单会话
- **THEN** 新建群正常反应（创建时已注册，未设工作区时用缺省）；单会话恢复时若有持久化工作区则用它、`NULL` 时用缺省，行为不变

### S-99f2d5d1443658e2.160d9c45d9ea636e 失败链返回真因并显示

**群链失败可归因** · 主规格

- **WHEN** 一条链因成员轮异常（如 `unknown_context` 或 provider 错误）进入 `failed`
- **THEN** `group.chain` 回包含非空 `error` 且含该原因文本；界面 `group-chain-error` 显示该真因

### S-fc7f41042d1d1978.5f287ea060b1be3b 非失败链不带旧错（回归守卫）

**群链失败可归因** · 主规格

- **WHEN** 链 `completed` 或 `cancelled`
- **THEN** `group.chain` 的 `error` 为 null；界面不显示 `group-chain-error`

### S-4352cfab3072145b.00319989011ae8e4 建组带工作区会落库

**组工作路径切换** · 主规格

- **WHEN** 客户端调用 `group.create {workspace: <已存在目录>}`
- **THEN** 返回的组带该 `workspace`，`group.list` / `session.list` 读回同一值；核心重启后该组仍在该目录（见「群上下文跨核心重启存活」）

### S-a93425472db1b995.45c633f85256da99 切组工作区写库并传播

**组工作路径切换** · 主规格

- **WHEN** 客户端对一个有两个成员的组调用 `group.setWorkspace` 指向另一个已存在目录
- **THEN** 返回的组 `workspace` 为新值、库中该列已更新；组与两个成员的上下文都切到新目录；下一次成员轮在该目录里读相对路径

### S-8995150eebd931bd.7d42bf5b55c14c21 非法路径与忙状态不改任何状态

**组工作路径切换** · 主规格

- **WHEN** 客户端调用 `group.setWorkspace` 传不存在 / 非绝对 / 指向文件的路径，或该组正有反应链 / 成员在运行
- **THEN** 分别返回可归因错误 / 可归因 busy；组上下文、成员上下文与 `sessions.workspace` 都保持原值，随后一次成员轮仍在原目录

### S-c3d67f83cc02a39e.0238ec23982df09f 传播失败可归因且下一轮收敛

**组工作路径切换** · 主规格

- **WHEN** 切换时某个成员实例的上下文更新失败（例如上下文已失效）
- **THEN** 返回可归因错误并点名该成员；组与库已切换到新目录，该成员下一轮开始对齐到新目录（不退化为静默失败）

### S-fc73adb19748ab24.6c14ad4db13e4350 群工作路径下方紧邻群公告

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 用户打开一个群聊（`xl` 及以上，成员名单是静态右列）
- **THEN** 页面存在 `group-workspace` 栏，显示该组当前工作路径，下方紧邻群公告，公告下方为成员名单（`group-members-list`）；成员卡片、齿轮面板、双标签都不受影响

### S-d72fc0f8b9c8eb4f.9fb04a3df126f043 长路径截断且可看全文

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 组的 `workspace` 是一个很长的路径
- **THEN** 栏内路径单行呈现并保留末级名称，显示 PC 归属、右栏不出现横向溢出，该元素的 `title` 是完整路径；打开的选择框以该完整路径为起点（框内地址栏逐字显示，可编辑）

### S-98a343bb8daca5f4.141b17d52bc8ff60 地址栏可编辑且与文件夹同步

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 用户在群文件夹选择框的地址栏输入一个已存在目录并按 Enter（或点「跳转」）
- **THEN** 客户端用该路径调 `workspace.listDirs`，成功后列表 / 面包屑 / 地址栏都切换到该目录，地址栏值始终等于当前文件夹；输入非法路径时框内就地显示含路径与原因的错误、列表与地址栏仍停在原目录、不发任何 `group.setWorkspace`

### S-600533544e0f10e1.4785ffb8af73714a 在栏里切换成功

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 用户在栏里点「切换」，在文件夹选择框里点进一个子目录并点「选择此目录」
- **THEN** 客户端发出 `group.setWorkspace {groupId, workspace: <该子目录绝对路径>}`（payload 逐字可断言），成功后栏显示新路径、成员名单与时间线不丢；MUST NOT 发出 `session.setWorkspace`

### S-b9e1865e25cf70ed.4aa97982247d8e18 保存失败就地可归因

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 用户在框里选中一个核心拒绝的目录并点「选择此目录」，核心返回可归因错误
- **THEN** 对话框内就地显示该错误（含路径 / 原因），对话框保持打开，栏里仍显示原来的已保存路径；页面无未捕获异常

### S-bf124693142223a8.dfd7d0b04da56d87 选择框盖住群视图顶栏

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 用户点「切换」打开文件夹选择框
- **THEN** 群视图顶栏中心位置的命中元素属于该对话框（层级高于顶栏与主区覆盖层），顶栏按钮不可被误点

### S-4420d168f4336cd9.e306f7b43f946b16 链运行中不能切

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 该组正有反应链 / 成员在流式
- **THEN** 「切换」按钮禁用并给出可读原因（悬停 / 文本可读），点击不发任何写请求；链结束后可切换

### S-0a70571d42ef1087.dbaf4762ec93f90f 窄屏收进成员抽屉

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 浏览器宽度低于既有 `xl` 断点，用户打开群聊
- **THEN** 右栏默认收起；打开「成员」抽屉后从上到下依次显示群工作路径、群公告和成员，用户可在抽屉内切换工作路径；页面没有横向溢出，会话列表仍可见、不被覆盖

### S-e87abca066f3d59b.b8d3fc53f6ec852b 工作路径与群公告各自独立

**web 组视图的群工作路径栏** · 主规格

- **WHEN** 检查该栏的界面元素
- **THEN** 只有工作路径的显示 / 「切换」控件，没有公告正文输入框、公告历史或未读标记；切换工作路径只更新目录

### S-e6198ff35af4654d.35763c202746491f 群聊发送区只有回复对象下拉

**群聊不提供会话级模板选择器** · 主规格

- **WHEN** 用户打开一个多人群聊会话
- **THEN** 发送区有 `speaker-select`（桌面高度 `h-7`，手机可独立点按）、文本输入与发送按钮；页面上没有会话级模板下拉（`template-select` / `composer-template-select`），也没有 `group-template-note` 说明条；成员模板入口只在成员名单的成员编辑里

### S-a6062285bbf27f1f.88b377f910662a06 群聊打开时强制选择模板不发 RPC

**群聊不提供会话级模板选择器** · 主规格

- **WHEN** 页面上不存在会话模板下拉，或有人程序化派发 `change` / 选择事件试图对多人群聊切模板
- **THEN** 客户端不发出 `session.switchTemplate`，群会话的 `agent_type` 与成员配置都不变

### S-f15715d47f685c9f.818470a5a5dd8c93 单聊模板下拉不带到群聊

**群聊不提供会话级模板选择器** · 主规格

- **WHEN** 用户从单聊切到群聊，再切回单聊
- **THEN** 群聊主区没有任何会话模板控件；切回单聊后模板下拉只在单聊输入区出现（群聊不会因为共享输入区组件而多出一个下拉）

### S-01bd33ac4480ff8c.bd1f578feb56a265 慢成员不挡快成员

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组里「甲」开始一个长任务（如 30 分钟工具轮），「乙」空闲且有未反应消息
- **THEN** 「乙」立即起跑自己的反应轮，不等「甲」完成；`runningMemberIds` 同时含甲乙

### S-2f8a647ecbdcf6b8.aba0635ea9bfe5f3 同伴回复下次装配可见（catch-up）

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组「乙」的反应轮在途时「甲」产生公开回复
- **THEN** 「乙」的在途视图不被插入该回复；「乙」下一次起跑装配时视图包含「甲 说：…」

### S-1454a5d81ca77ecc.9fc64b7338ed6103 quiescent 自然收敛

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组所有可反应成员都对最新公开消息反应过（回复或 PASS），且无在途成员
- **THEN** 链以 `status = completed`、`stopReason = all_passed` 收尾，不再发出新的模型请求

### S-24fc86dfb1349faf.52ccdab6cd15ab3b 预算耗尽只停新反应、在途跑完

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组预算耗尽时「甲」的长任务仍在途
- **THEN** 不再启动新反应；「甲」不被取消、跑到完成；drain 后链以 `stopReason = round_cap` 收尾

### S-987ba044e763220c.b2bea2613b998583 失败隔离不中止整链

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组「甲」的反应轮硬失败（provider 报错），「乙」在途、「丙」可起跑
- **THEN** 「甲」记 failed（`turn.failed` 可归因）、「乙」继续跑、「丙」照常起跑；链不进入 failed

### S-9f09a4595770b1a5.c84ebc43a8d48f94 全员失败才 failed

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组全部参与成员的反应轮都硬失败
- **THEN** 链以 `status = failed`、`stopReason = failed` 收尾，steps 带各成员失败原因

### S-84deb49a36a58c99.df6c1a872cc0ebf3 文件写跨成员排队

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组「甲」「乙」同时调用 `write_file` / `edit_file`（同一组工作区）
- **THEN** 两个写操作经工作区写锁串行执行（不交错）；两人的读类工具照常并行

### S-e0d02731dad6913b.64f48d72ead9bb2f 子 Agent 写不逃逸

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组「甲」经 `spawn_subagent` 派生的子 Agent（继承组工作区）调用 `write_file`，同时成员「乙」直调 `write_file`
- **THEN** 两路写经同一工作区写锁串行（锁键 = 工作区路径，子 Agent 与成员同键）

### S-5b1c9cdfe7e8728d.2537493ad121db92 run_command 不排队（已知限制）

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组两名成员同时调用 `run_command`
- **THEN** 两个命令并发执行（不取组级写锁）；该限制写入用户文档

### S-a6b1e6c85b1b743e.33209b2f1ebe4363 取消停在途成员

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 并行组链运行中客户端对组调用 `agent.cancel`
- **THEN** 全部在途成员被取消、不再启动新成员，回包带 `reactionChainStopped: true`；链状态 `cancelled`

### S-64aa6b2a27126113.49a44339e23f1f55 开关关闭逐字串行

**群聊并行反应模式（每组开关）** · 主规格

- **WHEN** 组 `parallel_enabled = false`（含全部迁移回填的旧组）
- **THEN** 轮结构、串行可见性、轮末触发、失败中止链、`runningMemberId` 单数语义与并行化前逐字一致

### S-673fd34aa846e47d.16da88f40598884e runningMemberIds 复数暴露

**并行组的可观察状态与界面** · 主规格

- **WHEN** 并行组「甲」「乙」同时在跑，客户端读 `group.list` 与 `group.chain`
- **THEN** 两处 `runningMemberIds` 都含两个成员 id；`runningMemberId` 等于首元素

### S-57072ed3e3e162b4.c51d776225b42f06 多成员同时显示运行中

**并行组的可观察状态与界面** · 主规格

- **WHEN** 并行组两名成员同时在跑
- **THEN** 两张成员卡都显示绿点脉冲 + 「正在反应…」可读文本；完成者变灰点，另一人不受影响

### S-256b536f560a3569.c12c92419f02a15b 断线重连后多成员状态恢复

**并行组的可观察状态与界面** · 主规格

- **WHEN** 并行组两名成员在跑时 web 客户端断线重连（`streamingMembers` 内存态丢失，靠 `group.list` 恢复）
- **THEN** 两张成员卡都按 `runningMemberIds` 恢复「正在反应…」，不只首元素

### S-a3967f1443689545.37d29d4217a9510b 组设置里切换并行开关

**并行组的可观察状态与界面** · 主规格

- **WHEN** 用户在组设置区切换「并行反应」并保存
- **THEN** 走 `group.update` 持久化、下一次链生效；链运行中该开关禁用

### S-5e0345c5139b3ae8.f58dc9f67c590177 部分失败在链结束提示中可辨

**并行组的可观察状态与界面** · 主规格

- **WHEN** 并行链收尾（`all_passed` / `round_cap`）且 steps 含 failed 成员
- **THEN** 界面在链结束提示中点名失败成员（计数或名字），不与「全员成功」不可区分

### S-2cedbb622972eaa7.eb722d2d2948a3a4 多人群开启自发反应时由群主主持

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 用户把成员「甲」设为群主（`group.update {ownerMemberId: 甲}`），随后一条只与经济相关的消息触发反应
- **THEN** 先由甲的**成员实例**（与它发言同一个实例）跑一轮合并轮；若它 `members: ["丙"]` 且 `pass=true`，只有「丙」起跑，「乙」零调用零预算；`routingDecisions` 记 `{ownerMemberId: 甲, selectedMemberIds: [丙], fallback: false, model: 甲的生效模型}`

### S-bed559e2564f77a4.a66736df87a801c0 群主每轮都可以自己发言

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 合并轮返回 `pass=false` 且 `message` 非空
- **THEN** 群主这一轮作为普通成员产生一条公开回复行（与 `group_react` 的 `pass=false` 同口径），公开时间线可见；同轮的 `members` 照常生效

### S-a1bbc3516a91e6ca.afb9f925545fa188 群主把自己写进 members 被忽略

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主返回 `members: ["甲", "丙"]`（甲是群主自己）且 `pass=true`
- **THEN** 「甲」从安排列表里被剔除并写一行核心日志；`selectedMemberIds` 记 `[丙]`；群主本轮不发言（只由 `pass=true` 决定）

### S-186200ac4420b921.91ca87088636ab9d 群主被 @ 点名时必须发言

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 用户消息 `@甲` 点名身为群主的「甲」
- **THEN** 「甲」的合并轮按 mention 强制语义要求发言（`pass=false` 且正文或合法附件非空；`pass=true` 按 `forced_pass` 记失败），同时照常给出 `members`；`members` 里的其他成员照常起跑

### S-bf1a6dd065a96ce4.a0fbb0365cae2596 wave 屏障——群主等代表说完再总结

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主一轮点名 `members: ["乙", "丙"]`，乙、丙各自起跑
- **THEN** 群主**自己的下一轮**等乙、丙都到达任一终态 step 状态（`kReactionStepStatuses` 封闭词表，含失败 / 取消 / 各沉默形态）后才起跑；乙、丙之间互不等待；中途新的公开消息不打断这一波

### S-67b7cea1cba3ae33.e72044ff3cd31603 @ 其他成员不被 wave 阻塞

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主刚点名乙、丙，用户又 `@乙` 发了一条消息
- **THEN** 「乙」立即按 mention 强制轮起跑（不等待 wave）；群主下一轮仍按 wave 收尾后再起跑

### S-7c93bbbaa33b6c79.ce3ef500be662436 群主轮计入预算并被上限截停

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 有群主的并行组 `maxRounds = 1`，一条触发让群主点名两名成员
- **THEN** 群主轮计 1 份预算、被点名成员各自起跑（按并行口径各计 1）；预算耗尽只停新启动，在途跑完；群主继续点名不会突破上限（`stopReason = round_cap`）

### S-95bcce76beb34494.f85dd2243a850b95 群主纠正成功或发生运行错误

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主合并轮连续 4 次返回非法 `group_route`，第 5 次合法；或群主实例不可用 / provider 错误
- **THEN** 前四次非法调用各收到一行 is_error 结果，第五次合法调用正常收尾；外部失败时记录 failed 和可归因的 error，无路由决定、公开错误行或派发；未恢复的错误导致本次失败

### S-2be1370375630dad.014b3a06ae7bbcca 群主轮选空且不发言 ⇒ 自然收敛

**群主与发言路由** · 主规格

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员，没有待处理工作或未恢复失败
- **THEN** 无成员起跑（除 mention），链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`、`fallback: false`，`reason` 说明「群主判断无人需要回应」

### S-2be1370375630dad.c029b7843f1836bf 群主轮选空且不发言 ⇒ 自然收敛

**群主与发言路由** · preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 合并轮返回 `pass=true` 且 `members=[]`，且没有在途成员，没有在途操作或未恢复失败
- **THEN** 无成员起跑（除 mention），链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`、`fallback: false`，`reason` 说明「群主判断无人需要回应」

### S-ace069d91197f9d8.ede31ea1ad5b026e 群主点名后自己先发言

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 合并轮 `pass=false`（有公开回复）且 `members: ["丙"]`
- **THEN** 群主的公开回复照常落库，但**不推进触发**；「丙」按 `members` 起跑；群主自己的下一轮仍受 wave 约束（等丙终态）

### S-e30578f251c2c863.254299b0c0b358e1 mention 必应在群主点名之上（首个反应轮）

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 用户消息 `@乙`（本次发送用户文本点名）但群主 `members` 只给了「丙」
- **THEN** 首个反应轮「乙」无条件起跑且排最前（mention 强制），「丙」按群主点名起跑；群主无权否决点名；后续反应轮不再因该次点名强制「乙」

### S-1cd962fcda029318.7256feb49e614c01 定向轮不经过群主轮

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 客户端带 `speaker` 点名「甲」发送（或安静态 `@mention` 定向）
- **THEN** 不执行群主合并轮，「甲」直接起跑；`routingDecisions` 不新增记录

### S-50be2ca305993369.0bb8141e29e0162d 先转让再移除

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 用户直接移除群主甲，或转让与移除目标成员乙并发发生
- **THEN** 直接移除失败且不停止原链。并发写入后始终保留一名有效群主，失败操作不改变成员、权限或上下文

### S-8e58e15a0eff1bcf.1ee177595dcbd367 换群主模板即换编排大脑（并丢失实例上下文）

**群主与发言路由** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有「链中编辑成员先停链再执行」级联处理；甲的成员实例被重建，此前积累的实例上下文（含压缩摘要）丢失；下一条链的群主轮从空实例上下文、按甲的新生效配置执行

### S-6e1cd155a6431ba1.7bd4704958974ab2 旧群缺少群主

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 旧多人群没有有效群主且收到发送请求
- **THEN** 返回 owner_required，保留查阅和选主入口，不写入新消息、不调用模型、不授予任何成员发布权

### S-aa48719bb6f9ce03.190aaad3586f47d7 归因形状不变

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 捕获任意一次群主轮的 `routingDecisions` 项
- **THEN** 键集合恰为 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`；`selectedMemberIds` 是过滤自点名后的有序名单；`inputTokens`/`outputTokens` 是群主合并轮增量

### S-aafcb27da5ee0bb3.95471920c1a9f1c5 外部主持不产生隐藏的选人调用

**群主与发言路由** · 主规格 / preserve-lossless-agent-history (MODIFIED) / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** A 在来源群显式指定子群 B 和 C 处理一次委托
- **THEN** 目标链只调度 B 和 C，各自在目标群运行，A 无目标群模型请求。两人都不能以自己被点名为由获得发布或执行权限
- **AND** 多人外部主持群收到未指定接收人的普通发送时返回 recipient_required，不写入触发消息，也不回退到全员反应

### S-69a78d7aab12b8d0.bbac7120bf992b32 三必填 schema

**group_route 合并轮工具与危险区守卫** · 主规格

- **WHEN** 读取 `kGroupRouteToolDefinition` 的 `input_schema`
- **THEN** `required` 恰为 `['pass', 'message', 'members']`；`pass` 是 boolean、`message` 是 string、`members` 是 array（items: string）

### S-32677a3763ae1033.96fe2e2a5192aa14 pass/message 就是群主自己的反应

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主轮返回 `{pass: false, message: "我来总结", members: ["丙"]}`
- **THEN** 群主产生一条公开回复「我来总结」；「丙」按点名起跑；`pass=true` 时 `message` 被忽略、不产生公开行

### S-bb3cf2555415a015.c60fdb01f1585c15 自点名被过滤且留日志

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 名单是「甲、乙、丙」、群主是「甲」，返回 `members: ["甲", "丙"]`
- **THEN** 校验通过，安排列表为 `["丙"]`；`routingDecisions.selectedMemberIds` 为 `[丙]`；核心日志写明「群主把自己写进 members，已忽略」

### S-ac8a493c913a13cb.d20a3aebcb95e27e 群主在预算内纠正后派发

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主轮连续 4 次返回未知名字 `["小D"]`，第 5 次返回合法 `members: ["丙"]`
- **THEN** 前四次各回匹配 id 的 is_error 结果；第五次合法调用正常收尾且仅派发一次，fallback 为 false

### S-a571e384296d13e7.f0e365edc1c61ba9 纯文本轮得到一句话提醒

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主合并轮返回纯文本、没有调用任何工具，本轮仍需显式交卷
- **THEN** 在预算内追加私有 user 消息「请以 group_route 收尾。」；耗尽时标明本轮自动纠正已暂停

### S-c1de3572dbddd809.52e667e339d18191 危险区 P1 形状被改写

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 请求危险区为 `[纯文本 assistant, 带 thinking 的 assistant]`，思考模式开启
- **THEN** 纯文本那条被改写为 user 注记（内容原样保留、带固定前缀），带 thinking 的那条保持 assistant 原样；请求不再含无 thinking 的 assistant

### S-4d8eb02c5edfe486.80358c345c4fed34 危险区 P3 形状被改写

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 请求危险区为 `[带 thinking 的 assistant, 纯文本 assistant]`
- **THEN** 纯文本那条被改写为 user 注记；带 thinking 的那条保持原样

### S-51e78d3c5e9c06f1.d8e799aa756cbb82 危险区 P4 形状被改写

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 请求危险区只有一条纯文本 assistant
- **THEN** 它被改写为 user 注记（不丢弃、不改库）

### S-14f13d9db5f2526e.cfa4894cf2cb4faf 尾段之外与带 thinking 的历史不动

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 无 thinking 的纯文本 assistant 出现在最后一条 user **之前**，或该 assistant 带 thinking
- **THEN** 它保持原样；守卫只处理最后一条 user 之后的 assistant 连续段

### S-3c584e035807c7df.f26e0e2414be2753 思考模式关闭时不改写

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 本请求思考模式为 disabled，危险区里有无 thinking 的 assistant
- **THEN** 请求原样发送（该模式下 API 不要求回传 thinking）

### S-bdb441ab0188edac.3b9b6c846fe16f1e 群主轮工具面不注入 group_react

**group_route 合并轮工具与危险区守卫** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 捕获任一次群主合并轮的模型请求
- **THEN** `toolsJson` 含该成员生效工具与 `group_route`，**不含** `group_react`；普通成员轮的 `toolsJson` 含 `group_react`、不含 `group_route`

### S-112038fc529521f5.2dbb887a2425e2b6 转让群主

**群主管理界面** · 主规格

- **WHEN** 用户在乙的卡片上选择「设为群主」
- **THEN** 调用 `group.update` 将 ownerMemberId 改为乙，保存成功后徽标和群设置同步变更，失败后保留原显示

### S-f0a8e8f229a48ad5.0271eaa779c8e3da 群主徽标可读

**群主管理界面** · 主规格

- **WHEN** 组有内部群主「乙」
- **THEN** 乙的成员卡显示可读「群主」徽标（读屏可达，非仅颜色区分）；其它成员卡无徽标

### S-9fe1b0ccf15223ea.e219f3263bf41f6e 链运行中群主管理禁用

**群主管理界面** · 主规格

- **WHEN** 反应链运行中
- **THEN** 群主转让及移除操作禁用并给出可读原因，服务端拒绝相同的并发请求

### S-6616a131006a0ec1.a539e472fbecf962 只显示外部身份的管理能力

**群主管理界面** · 主规格

- **WHEN** 操作者查看外部群主 A 与唯一内部成员 B
- **THEN** A 显示来源和外部群主身份，不能在此修改 A 的实例模板、查看 A 的私有上下文或将 A 选作本群回复者。B 可直接回复且没有群主徽标

### S-65daafa71c50ba16.9f5bf3f1b1c8a4c5 外部成员首轮与后续触发

**外部 harness 成员** · 主规格

- **WHEN** 群成员使用外部执行目标参与多轮对话
- **THEN** 外部成员的上下文 SHALL 按「native-thread 增量上下文与 bootstrap」投递：通过对应协议在原生会话注入人格；首轮 turn 发 bootstrap 情境（群名册 + 触发消息），之后只投递该成员 `external_last_seq` 之后的新公开行，并 MUST 经逐成员投影过滤（他人私有行剔除、他人公开行加「Y 说：」、用户消息原样），且 MUST 去掉作者是本人的公开行。群成员名册 SHALL 每轮现读，成员增删/改名在下一轮外部输入里可见。外部成员 MUST NOT 参与本产品的层级压缩：`summary_nodes` MUST NOT 出现它的成员作用域行；它 MUST NOT 产出 `ContextBreakdown` 或占用环。

### S-471882932be35077.984b17d886c2d77a 正常或强制反应轮完成

**外部 harness 成员** · 主规格

- **WHEN** 外部成员提交反应结果或遗漏交卷
- **THEN** 外部成员的反应轮需要显式交卷时 SHALL 通过 MCP 工具 `group_react` 表达沉默/发言（见「作为 MCP server 的 group_react 桥」），语义与内置完全一致：`pass=true` ⇒ 不写公开行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与所选图片或视频；两者均空 ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`；交卷 SHALL 遵守同一有界预算，非法调用回一行 isError 结果，仍需交卷却缺交卷时的私有提醒为「请以 group_react 收尾。」。最终公开行 SHALL 存交卷正文与已核准的公开图片或视频引用、`author` 为该成员 id、`visibility=public`；思考与工具过程 SHALL 落 `private-to-author` 行。MUST NOT 回退到文本 `[PASS]` 匹配。

### S-7f3ff5eb510469b6.be4a86568a0dc712 外部成员详情与生效值

**外部 harness 成员** · 主规格

- **WHEN** 用户查询群列表、查看成员或编辑覆盖
- **THEN** **界面（覆盖既有「成员卡必须有占用环」「成员视图按快照显示」的适用范围）**：外部成员的成员卡 MUST NOT 画占用环（紧凑环与完整环都不画），SHALL 显示可读的「外部」徽标（文本，非仅颜色）；工作状态徽标照旧。`group.view` 对外部成员 MUST NOT 返回用历史拼的假快照，也 MUST NOT 复用「本次运行内没发过言」的文案；它 SHALL 返回外部占位（`external: true` 与一段可读说明：上下文由外部 harness 原生 thread 管理、本视图不显示占用环、thread 丢失后更早的 native 历史不可恢复）。`group.list` 的成员 `effective` 对外部成员 SHALL 给 `{providerKind, model, thinkingEffort}` 一类可读字段，MUST NOT 声称它使用本产品的工具清单或窗口；成员编辑面板的「生效结果」对外部成员 MUST NOT 渲染本产品的工具清单/思考模式，SHALL 改为显示 provider 类型、模型、思考强度与一句「工具由外部 harness 自带」。

### S-d36ec1a1dec3c724.0ad7b7da022bb1ab 覆盖层与成员释放

**外部 harness 成员** · 主规格

- **WHEN** 用户调整成员覆盖或销毁成员实例
- **THEN** 外部成员的覆盖层 SHALL 应用「提示词追加」「思考强度」与「`tools` 子集」三项，与内置成员同语义（2026-12-05 用户裁定；`tools` 子集收窄该成员经 MCP 桥暴露的应用工具面）；成员编辑面板 SHALL 对外部成员提供该控件。移除外部成员、删除组、删除会话与应用停机 SHALL 按实例生命周期回收其外部进程（见 `external-harness-agent`），MUST NOT 留下孤儿。

### S-8a43e7fef5c7f601.42978c14a0fbfff7 任命与主持

**外部 harness 成员** · 主规格

- **WHEN** 群主变更或进入群主合并轮
- **THEN** 外部成员可担任群主。`group.update {ownerMemberId}` 对外部成员与内置成员**同语义**接受。外部群主的合并轮 SHALL 由其 runner 执行：turn 输入带当前职责与可见群名册，需显式交卷时，`group_route` 经 MCP 桥交卷（按群规模确定的必填字段与可选附件字段的 schema 与内置逐字一致；交卷纪律与 `group_react` 同款——闩锁 / `isError` 一行 / 有界纠正，提醒句为「请以 group_route 收尾。」）；自我提名过滤、空白不敏感名单匹配、波次屏障、预算计次全部复用 `group_service` 既有逻辑，MUST NOT 因群主是外部成员而特判或跳过。群主选择入口 SHALL 对外部成员照常可选。

### S-97539fb7679aedc1.fec9610a73b8ab26 混合组里外部成员照常反应

**外部 harness 成员** · 主规格

- **WHEN** 一个组里有一个内置成员与一个外部成员，自发反应开启，用户发一条公开消息
- **THEN** 两位成员都按既有候选规则起跑；外部成员的步骤出现在 `group.chain` 里，状态取值与内置成员一致

### S-49ddc36cebff486c.8676cc02e901a055 @mention 对外部成员同样强制

**外部 harness 成员** · 主规格

- **WHEN** 用户消息 `@外部成员甲`
- **THEN** 首个反应轮「甲」无条件起跑且排最前；它的 `group_react` 结果按强制轮口径记 `replied` / `forced_pass` / `forced_empty`

### S-ac99e6b448417d81.ce0b816970cc10f9 并行组外部成员空闲即起跑

**外部 harness 成员** · 主规格

- **WHEN** 并行组里外部成员空闲，一条新的公开消息触发
- **THEN** 它按并行语义起跑，不阻塞其它成员；未提交附件时其公开回复只含正文、作者归属正确

### S-1337351346ebb821.9a517625dfc3781b 只投递公开增量

**外部 harness 成员** · 主规格

- **WHEN** 外部成员上一轮之后，组里新增了一条用户消息、一条内置成员的公开回复与一条内置成员的私有工具行
- **THEN** 发给外部成员的输入含前两条（带归属）、不含私有工具行；也不含该外部成员自己此前的公开回复

### S-07a7f183a72b109c.a2c908d67bf125cb PASS 走结构化工具

**外部 harness 成员** · 主规格

- **WHEN** 外部成员调用 `group_react {pass:true, message:"这轮不补充"}`
- **THEN** 不写公开行、时间线看不到这句话，`group.chain` 该步为 `passed`（强制轮为 `forced_pass`）

### S-a8d7e63d4e894a93.a6bb04a616f5f39d 提醒 turn 中交卷成功

**外部 harness 成员** · 主规格

- **WHEN** 外部成员一个 turn 结束时仍有答复义务但没有合法 `group_react` 交卷，随后在提醒 turn 里交卷
- **THEN** 在预算内发送单句私有提醒 turn；合法交卷后正常收尾，pass=true 时不写公开行

### S-6ff569febe42fbf6.877213d61e8f5404 成员卡不画环且有外部徽标

**外部 harness 成员** · 主规格

- **WHEN** 用户打开含外部成员的组视图
- **THEN** 该成员卡没有占用环（紧凑环与完整环都没有），显示可读「外部」徽标；内置成员卡行为不变

### S-df3a31e60dfe5c83.7f475574386e5cc6 成员视图给外部占位而非假快照

**外部 harness 成员** · 主规格

- **WHEN** 用户在成员视图里选中一个外部成员
- **THEN** 显示「上下文由实际外部执行器的原生会话管理 / 不显示占用环 / 更早的 native 历史在 thread 丢失后不可恢复」的说明；MUST NOT 显示「本次运行内没发过言」，MUST NOT 用历史拼一份 system/messages/tools

### S-222f444a45c29aef.023e962452230c84 移除外部成员回收进程

**外部 harness 成员** · 主规格

- **WHEN** 用户移除一个外部成员
- **THEN** 组先停链、该成员实例被销毁、其 App Server 进程被关闭（不留孤儿）；历史公开行仍按成员 id 归属

### S-28b7399453cf9688.cd4ebdf8ebbd2d52 覆盖层三项同内置语义

**外部 harness 成员** · 主规格

- **WHEN** 用户给外部成员设置提示词追加、思考强度与 `tools` 子集并保存
- **THEN** 下一次外部输入含追加提示词、外部 harness 收到对应思考档，且该成员经桥 `tools/list` 只见到子集内的应用工具；成员编辑面板对外部成员提供工具子集控件

### S-f49e92741fb14bb3.cff57a2e88b20715 外部成员可被设为群主并主持路由

**外部 harness 成员** · 主规格

- **WHEN** 用户把一个外部成员设为群主（`group.update {ownerMemberId: 外部成员}`）并发送一条公开消息
- **THEN** 群主合并轮在外部 runner 上执行，`group_route` 经桥交卷；选中成员的收窄起跑、波次屏障与预算计次与内置群主逐字一致

### S-7ed1e0b6325d8016.4c7d518fee7d92fe 混合群轮换群主

**外部 harness 成员** · 主规格

- **WHEN** 网关、Codex、两个 Antigravity 成员先按点名、自由反应、串行及并行发言，再依次升任和撤换 Antigravity 群主
- **THEN** 首个非定向触发即可按当前群主路由一次，旧群主恢复普通权限，保持各自原生历史和水位。公开回复、沉默、私有过程、公告和成员覆盖与 Codex 同义

### S-9fcf93dae580e640.2a87e27468d358fc 添加人与中文输入

**群聊输入、空群和成员活动可操作** · 主规格

- **WHEN** 打开待修复的旧空群并使用添加入口，随后用中文输入法给新成员写一行
- **THEN** 能从引导打开添加成员窗口，选择模板并确认显示名；在聊天输入框确认候选字不发送，完成组词后按 Enter 只发一次

### S-ecb8c416a6bb196f.9e82c8f8a1390794 文件复核与交卷

**群聊输入、空群和成员活动可操作** · 主规格

- **WHEN** 外部成员读文件后通过 group_react 交卷
- **THEN** 总视图显示一次读取摘要和一条公开回复，成员视图保留读取详情与已有的交卷信息；其他成员只收到公开回复，私有参数、结果、思考均不进入公开消息

### S-1b1d0c17b4c0c0ce.9480f64270daefec 换任后派工并保留历史

**混合群换任后首轮路由可核对** · 主规格

- **WHEN** 网关群主已成功调度 Codex 和另一网关成员，用户把这个已运行的 Codex 设为群主，发言人留空且消息不含强制点名
- **THEN** 新触发的路由决定归新群主，指定成员收到任务并执行，原群主按普通成员身份参与；重开群后仍能区分换任前后的公开发言和工具归属

### S-10ffcbd1a77e8e21.af190add889dc200 群主工具同步失败

**混合群换任后首轮路由可核对** · 主规格

- **WHEN** 新群主的客户端未能就绪，群主步骤因路由工具不可用而失败
- **THEN** GUI 显示本轮群主和 `group_route` 不可用的原因；步骤记录为失败，沿用既有无成员起跑的链收尾，结束「正在反应」指示，允许用户继续发送下一条任务

### S-86d8d0da7a4e5cda.f4663ae171dcb365 并行成员穿插发言并收到迟到结果

**群聊总视图按成员折叠工具动态** · 主规格

- **WHEN** 甲开始搜索，乙连续启动两次读取，甲公开发言，乙的两次读取随后逆序完成，乙又启动第三次读取
- **THEN** 同一入口的详情依次展示甲的搜索摘要、乙的两次读取摘要、甲的发言、乙的新读取摘要；每个结果更新自己的调用。成员轮次结束后，即使没有公开发言，新轮的调用也另起一组

### S-06ff6dbe999582d1.f379a79de98698f4 成功交卷、沉默与失败

**群聊总视图按成员折叠工具动态** · 主规格

- **WHEN** 成员仅成功调用 group_react 公开发言或选择沉默，或群主成功调用 group_route
- **THEN** 总视图保留公开发言，沉默和分派决策留在过程详情，成功内部动作不增加工具计数；实际失败可以定位到成员和失败状态，具体原因留在其有权查看的详情中

### S-314cb57612a680cf.b1820e329eef2e89 刷新与展开

**群聊总视图按成员折叠工具动态** · 主规格

- **WHEN** 用户展开乙的工具组并上翻，收到后台结束事件，然后补载更早一页或切回群聊
- **THEN** 展开状态和非贴底阅读位置保持稳定；重新打开会话仍可按同样顺序查看这些调用和公开发言

### S-b24bf7bdbaee04c2.bbbe2e9b88230baa 相同流程在两种后端的详情一致

**群成员私有过程按连续工具分组** · 主规格

- **WHEN** 普通网关成员与 Codex 成员分别产生说明、两个相邻工具（一个失败）、结论
- **THEN** 两者各自按「说明、2 次调用含 1 次失败、结论」展示。展开后可核对失败项及真实结果；重开后重现同样顺序，纯文字轮没有工具组

### S-b92327dedb6aa387.951297090f5d2b05 两个成员交错出图

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 普通网关成员和 Codex 成员交错完成生成，甲随公开发言提交自己的图片，乙沉默
- **THEN** 总视图在甲的发言上展示甲的图，乙的图只在乙的成员视图可见；重新打开群后归属、顺序和可见范围保持一致

### S-800f8a578042a3cc.de25fa10d6249c97 群主分享图片并分派任务

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 群主用有效的公开发言和自己的附件引用提交路由，同时点名一个成员
- **THEN** 公开发言展示图片并按原规则触发被点名成员；后续成员收到公开图片引用，有视觉能力且启用了 read_image 的成员可主动读取

### S-0476fe3bc22bf9ff.35f314d7c11855ca 非法引用和沉默不会泄露图片

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 成员在 `attachment_ids` 中填入别群、别人的私有附件或文件路径，或本轮只沉默
- **THEN** 非法引用返回可纠正的交卷错误，沉默按原协议处理，两种情况都不产生公开图片

### S-dc529f920bc1b3ef.b115b08813dcd18f 直接在群发言中附本机图片

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 具有本机文件读取能力的成员或群主在公开正文中使用 Markdown 图片或链接指向可读取的本机图片，包括工作区之外的文件
- **THEN** 宿主校验图片字节，保存归属于该成员的附件，并在链接原位置展示；原文件移动后仍可回放，代码示例保持字面含义

### S-8fea9658e659b63d.d116a2e6f767b296 仅交图片也可以回复

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 自愿成员、被点名的成员或群主以 `pass=false, message=""` 交卷，并显式提交至少一个合法图片 ID
- **THEN** 该步为 `replied`，产生一个带作者和图片的公开序号；正文与附件均空才按原规则记空回复。群主的成员名单独立生效

### S-cfc7a8adf020d966.f96a12126be19d18 沉默优先于附件

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 成员或群主以 `pass=true` 提交正文和附件列表
- **THEN** 两者都被忽略，不解析或公开图片或视频；群主的合法派单照常生效

### S-6c3b2f76a52e7143.1f23e8f48ac06fe5 公开提交的原子性

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** `pass=false` 的附件列表混有合法和无权公开的 ID
- **THEN** 整次交卷可纠正，公开行、附件关联及本次群主派单均未提交；修正后一次生效

### S-1f471c68d7f0a047.dc3f9dad3ac636e8 成员或群主只分享视频

**成员可以随公开发言分享自己的生成图** · 主规格

- **WHEN** 该成员通过 group_react 或 group_route 以 pass=false 提交自己的有效视频附件 ID，正文为空
- **THEN** 公开一次可播放的视频回复，重开仍可定位。pass=true 时忽略附件。混合图片和视频时任何非法引用都使整次提交失败，不能泄露其他成员的附件

### S-54a34d18285b6056.bb2a4d8b77d9be61 两段文字各自配图

**群聊公开发言支持在文字之间展示已分享的图片** · 主规格

- **WHEN** 消息依次写入“方案 A”、`![A](attachment:a)`、“方案 B”、`![B](attachment:b)` 和结论，已校验附件列表为 `[b, a, c]`
- **THEN** 同一气泡按“方案 A、图 a、方案 B、图 b、结论、图 c”显示，两张正文配图都不在文末重复；重开会话后顺序相同

### S-c0cd3407b50f74f1.fc48a18adbb6dd79 沿用普通附图和纯图片回复

**群聊公开发言支持在文字之间展示已分享的图片** · 主规格

- **WHEN** 成员仅提交附件列表，或正文是普通说明且没有 Markdown 图片节点
- **THEN** 图片依附件列表顺序出现，普通说明如有则出现在图片前方；旧消息没有附件时沿用原正文样式

### S-10d77f82285177d9.3d4a6aff5b7033a4 未分享的图片和缺失的图片

**群聊公开发言支持在文字之间展示已分享的图片** · 主规格

- **WHEN** 正文引用了未列入本条消息的 ID，即使该图曾在别条消息公开
- **THEN** 该位置只显示替代文本或中性占位，不查询附件、不发起浏览器图片请求，也不通过提示透露该 ID 是否存在；若引用属于本条消息但文件丢失，则原位显示缺失提示并继续展示后文

### S-482a865e73bc0bb6.4e3ecd7eb69e1eed 示例代码与重复引用

**群聊公开发言支持在文字之间展示已分享的图片** · 主规格

- **WHEN** 代码块、行内代码或转义文本中出现图片写法，或作者在正文两个位置显式引用同一张已分享的图
- **THEN** 示例只显示字面内容，不消耗文末附图位置；两个真实图片节点各自在指定位置展示，同一附件不会再在文末出现，也不会增加公开关联或重复占用模型图片预算

### S-b7d15845d8f4a9c0.d8041a56f5354ea8 已知私图 ID 也须检查读权限

**生成附件在读取时遵守视图可见性** · 主规格

- **WHEN** 甲生成图片但尚未公开，乙拿到其 ID 并通过附件读取、后续上下文引用或伪造请求成员字段尝试使用
- **THEN** 甲的成员视图可查看，乙和群总视图均取不到字节或路径；通过普通附件路径读取同一文件也被拒绝

### S-ebc3e1f11cf46f99.3f43a426e11194b0 权限来自已提交的公开消息

**生成附件在读取时遵守视图可见性** · 主规格

- **WHEN** 甲公开该图，群会话随后重开
- **THEN** 本群成员与总视图可按该公开消息读取同一成品；其他群持有同一 ID 仍被拒绝，甲的私有调用参数仍仅在成员视图中可见

### S-59d5056b7732cfd7.9df8c9b86a1445d4 只在调用时看图

**群成员按需读取公开图片** · 主规格

- **WHEN** 网关或 Codex 成员收到公开图片并按需调用 read_image
- **THEN** 初始输入只有引用；工具成功响应包含图片内容，重开后同一引用仍可读取，未公开的他人成品和别群附件均不可取

### S-c8aeca3fdb60f504.a1a05fa98b848bb6 文本模型收到公开图片

**群成员按需读取公开图片** · 主规格

- **WHEN** 已知仅接收文本的模型尝试用 read_image 读取引用
- **THEN** 返回可归因的能力提示，工具响应中没有图片数据

### S-c88e78a17f05e027.f0d344ca1454a782 网关或 Codex 发布无图简报

**群发言统一渲染 Markdown 和可点击引用** · 主规格

- **WHEN** 成员在无图发言中写出粗体小标题、带标题的新闻来源和本地报告链接
- **THEN** 两个视图都显示排版后的标题与可点击引用，从任一处都能打开同一份报告

### S-a1158cbd1262dbe7.138e1d7e951e4a08 文件引用与已分享图片交错

**群发言统一渲染 Markdown 和可点击引用** · 主规格

- **WHEN** 成员在两段文字之间用已授权的附件引用插图，正文还链接一份本地报告
- **THEN** 总视图和该成员视图均在原位置显示图片，点击报告标题打开文件预览，其他成员的私有过程仍遵循原有可见范围

### S-c8181e776a4c19bf.e7cb940f306380dd 按模板加入成员

**群信息用对话框添加成员** · 主规格

- **WHEN** 用户点加号、选择模板，改写建议显示名并确认添加
- **THEN** 名单中出现一个使用所选配置的成员，人数刷新，原模板保留；提交期间重复点击只产生一个成员

### S-958a2b115d3fe067.ef521fadf41d3717 取消及保存失败

**群信息用对话框添加成员** · 主规格

- **WHEN** 用户取消或按 Escape，或表单校验与核心保存失败
- **THEN** 取消时关闭窗口并将焦点送回入口；失败时留在窗口并显示原因及已填内容，明确未提交时可修正后重试。名单只显示成功加入的成员

### S-6ec0fe57dada1f3e.e5eecc5122ceeb58 无需手填即可邀请

**群信息用对话框添加成员** · 主规格

- **WHEN** 用户选择现有模板
- **THEN** 预填不重名的显示名，默认不聚焦文本框，展示权限及无法查看入群前聊天的提示，特别要求按需展开。断线保留草稿，结果未知时先核对原群名单，禁止自动补发或重复确认

### S-144e0fffcb8cfcc9.e8fc2e6c686d8a93 群主管理

**群信息用对话框添加成员** · 主规格

- **WHEN** 用户查看群主或处理旧群缺少群主的情况
- **THEN** 标明外部群主，按授权提供转让，禁止直接移除群主和忙碌时违规修改。仅旧群缺主时提供修复，操作后按当前成员身份读回

### S-44d32e3364a9660d.56fac0f61696128a 修改时有成员正在工作

**群公告为可维护的群共享系统指令** · 主规格

- **WHEN** 网关成员正在生成，用户将公告 A 改为 B 并保存，随后网关发起下一次请求，已有 Codex 成员开始下一次 turn
- **THEN** 在途请求继续完成，后续请求的有效指令各含一份 B，原共享段 A 已替换；群主路由也使用 B。保存不会发布聊天消息、触发派工或重置 Codex 线程

### S-1ed9c8043c06f03f.c7e820da27b1acff 旧群、清空及重启

**群公告为可维护的群共享系统指令** · 主规格

- **WHEN** 打开升级前已保存群共用说明的群，添加成员，然后清空公告并重启应用
- **THEN** 原说明可在公告中编辑，新成员加入时继承当时的公告；清空后重开的群显示设置入口，已有和新成员的后续有效指令均无旧公告。历史消息、实例原始快照、单聊、其他群和成员私有段维持原有内容

### S-d44ed81a93ebf351.79f3e5f5932dae7c 保存失败或取消

**群公告为可维护的群共享系统指令** · 主规格

- **WHEN** 修改公告后取消或保存失败
- **THEN** 群摘要及成员下次调用仍使用此前已保存的内容；保存失败时编辑器提供原因并允许重试

### S-73e639907a81659b.fa4a416c4dc45dff 纯文本与非法调用交替

**群聊步骤的有界交卷纠正** · 主规格

- **WHEN** 仍需显式交卷的同一成员先返回正文，再交非法发言参数，随后继续在两类错误间切换，四次纠正后仍无有效交卷
- **THEN** 群总览显示哪位成员未完成回复和可用操作，纠正四次的计数保留在成员步骤详情，核心停止请求；同一触发不会自动再起此步骤。群主未交卷时不派发；已在途的其他成员可结束各自工作

### S-47cc17bb7262fdf3.c346fcd7edd6f6ca 正常使用工具后在最后一次机会成功

**群聊步骤的有界交卷纠正** · 主规格

- **WHEN** 某成员在本步执行多轮普通工具，并在第四次纠正后的响应提交有效交卷
- **THEN** 普通工具工作不减少纠正机会，公开或沉默按原协议生效一次，其他成员各自的预算独立

### S-728b264a10c22d48.9ebc56068a6c9511 两端同时重试或选择结束

**群聊步骤的有界交卷纠正** · 主规格

- **WHEN** PC 和已配对手机同时要求重试同一暂停步骤，或一次重试请求因网络中断被重发
- **THEN** 仅在成员、身份、群、原触发及尝试版本仍有效时新开一个有界尝试，以原步骤展示两端一致的结果；已提交的发言、工具结果和派单不由宿主重放。用户选择结束后旧请求不得复活该尝试

### S-cffced760a3ebf63.7a3d8adc0c1a050a 取消、重连和历史兼容

**群聊步骤的有界交卷纠正** · 主规格

- **WHEN** 用户在纠正期间取消，或界面在暂停后重新连接并打开群
- **THEN** 已接受的取消终止后续请求，迟到结果不能再公开或派发。重连从核心读取当前有效操作，过期步骤仅供查看。无纠正字段的历史步骤继续呈现原有状态

### S-2a8d86d12199a828.97c01e662a7235b1 交卷预算已用完时工具被拒绝

**群聊步骤的有界交卷纠正** · 主规格

- **WHEN** 同一成员已经用完四次发言纠正机会，随后提交普通工具调用被拒绝
- **THEN** 工具结果仍返给该成员，允许后续合法交卷，发言纠正计数保持不变。已恢复的失败仅在过程详情可查，公开回答只出现一次

### S-00c86ae4e01d9a09.a4bdd7a1a53d28c1 自动和点名

**群聊区分操作者和回复对象并就地解释成员状态** · 主规格

- **WHEN** 用户点名、取消点名或使用允许自动回复的路由
- **THEN** 群资料说明本群当前的路由含义；提交遵守既有空 speaker、显式选人和正文 @ 规则，选择实名后保留用户为发送者；路由要求点名且缺少必要点名时就地提示。链运行中仍可主动发送一条新消息。

### S-44d5e9cec4115aa7.569d0acc006098da 部分失败与暂停

**群聊区分操作者和回复对象并就地解释成员状态** · 主规格

- **WHEN** 两位成员并行工作，甲已回复，乙失败或被核心暂停
- **THEN** 时间线旁分别标明成员和状态，乙的状态可展开原因、查看乙的成员视图；仅在核心报告该轮可以恢复时展示定向恢复操作。恢复、快速双击或返回历史均不重跑甲或重放同一工具。旧核心返回普通错误时显示详情和已有下一步。

### S-5ad9b159d3b862ce.cc8bfd392b160a77 旧卡与同一成员的新尝试

**群聊区分操作者和回复对象并就地解释成员状态** · 主规格

- **WHEN** 手机仍显示某成员的暂停卡，PC 先重试，同一步骤再次暂停并取得新的 attemptId；手机此时点击旧卡
- **THEN** 旧动作只针对原尝试。群总览和对应成员页读回最新卡片及可用动作，新尝试保持暂停，已完成成员的公开结果只有一条。刷新读回已结束的步骤时两端均收起操作。

### S-65db98e9bfaef0a4.8e5730cfaf466842 目录属于 PC

**群聊区分操作者和回复对象并就地解释成员状态** · 主规格

- **WHEN** 两端分别查看同一群的一对长路径，目录前缀相同、末级分别为 alpha 和 beta，随后查看盘符根或默认目录
- **THEN** 摘要可直接区分 alpha、beta；可展开完整原始路径，根目录显示盘符或共享根，默认值显示既有缺省说明。Android 的文字指出目录位于 PC，关闭详情后仍在同一群。

### S-2a35a2408fbc7cbb.b895a58f9b3c163f 点名只对本条生效

**群聊区分操作者和回复对象并就地解释成员状态** · 主规格

- **WHEN** 用户通过 @ 选人再发送
- **THEN** 展示可移除标签，使用 speaker，不向正文重复插入名字。接受后只清除本次草稿的一次性选择，保留新输入和显式固定项。失败保留选择，目标离群时要求改选，不静默转给其他人

### S-af2211733b97035c.be9f2d528b91ed66 成员已交付但后台通知回报失败

**群聊区分操作者和回复对象并就地解释成员状态** · 主规格

- **WHEN** 同一成员在同一请求已公开回复两次，随后 job-settled 步骤失败
- **THEN** 群总视图 SHALL 保留公开结果且不重复展示成功提示，单独标明后台通知回报失败，不把已存在的回复说成未回复，不重复展示同一错误。原步骤和成员私有详情保留

### S-1b4efe5f33e5a629.2773f10aaed40ebd 两次交错发送保持各自归属

**正式 Rust 核心拥有群聊调度与任务身份** · 主规格

- **WHEN** 同一群以前后两个发送 ID 提交任务，第二次在第一次的成员执行结束前受理
- **THEN** 两次派工的工具与公开交付可按原发送 ID 查询，后到请求不会覆盖已有步骤的归属；重新连接后的查询得到相同结果

### S-d91410285363586f.c30ef0be414a1aba 单成员失败后只重试原步骤

**正式 Rust 核心拥有群聊调度与任务身份** · 主规格

- **WHEN** 并行成员中一个失败、另一个已经交付，用户显式选择重试失败步骤
- **THEN** 仅原步骤的新尝试获得执行权，已成功交付保持一次，重复或失效的重试不会重新派发

### S-39e12b56af3d0c17.6d315ccb248a1343 取消、可见性和恢复

**正式 Rust 核心拥有群聊调度与任务身份** · 主规格

- **WHEN** 群链取消、成员或工作区变更，或客户端断开后恢复
- **THEN** 已提交记录可按原标识读回，过期尝试不得发布晚到结果，成员输入只包含原有可见范围，客户端断开本身不取消任务

### S-e4510f4de9769a37.b3a7d079fab0c6ce 全员沉默

**待领工作交回群主** · 主规格

- **WHEN** 群主发布任务后，所有被选成员都结束本轮且没有认领
- **THEN** 有可用轮次时群主收到待领编号、标题、接收者及实际结果，可自领、重新安排、明确失败或删除不需要的工作，提醒本身不公开发言也不授权
- **AND** 无人调用认领时不得显示认领失败。无可用接收人、步骤失败和实际认领被拒分别留证

### S-e674a085103507d1.0fffc0e8e73d36c6 部分认领或正常接话

**待领工作交回群主** · 主规格

- **WHEN** 本次发送中新发布、采纳或重开的工作部分仍为 open，成员公开发言已触发下一次主持
- **THEN** 将仍待领、待验收及执行异常的工作附在该次主持步骤，已接手的工作不再列为待领
- **AND** 同一发送内清单、状态和交接结果均不变时不重复提醒。无正常主持机会且允许继续时才另起一次计入预算的主持

### S-e04fddc37c0e7e66.23629eecab760d4a 交接有新结果

**待领工作交回群主** · 主规格

- **WHEN** 同一工作退回后仍为 open，接手人结束本次响应且未认领
- **THEN** 即使群主此前已见过该编号和状态，本次新结果仍须在预算允许时交回当前群主一次
- **AND** 同一次开放中无资格变化的相同人员组合，重复点名、换序、重放或轮流重试已处理的组合不得导致自动循环。新的退回、改派给新人或资格实质变化允许新的交接

### S-9344a9f8b8179722.65e5ebdf69cb108c 终止条件

**待领工作交回群主** · 主规格

- **WHEN** 链已取消、串行成员硬失败、按原有计数规则无可用轮次或群主路由失败
- **THEN** 不因剩余工作重新启动主持，按终止原因结清本次工作，不增加轮次或另起发送
- **AND** 群主已得到处理机会且没有新安排时，按自然结束规则结清剩余工作，不保留暂缓状态

### S-503f7ee59aee4f06.6071fbe8c846971d 交接过程可核对

**待领工作交回群主** · 主规格

- **WHEN** 操作者通过 `group.task.get` 查看本次发送及群聊过程
- **THEN** 可按权限关联工作、派工说明、接收步骤、实际结果、后续主持及结清原因，兼容旧记录和原有待领、待验、异常字段。公开事件不得泄露私有内容、修改意见或执行编号
- **AND** 默认聊天不逐条复述流转。已恢复的尝试留在过程，最终未完成时说明实际影响和原因

### S-85ecd422d04a3ce3.d393c4a23e038d89 有群主的群

**正式群聊统一工作授权入口** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主发布工作或审批成员提议
- **THEN** 群主可在发布后的其他步骤自领或留给成员认领，未领取前群主也不能直接使用受限工具
- **AND** 普通成员可以提议，不能直接发布或审批，群主已有任务时仍可处理管理动作但不可再领

### S-8d4a35f678a4cb00.2db95cd479856200 单成员群与旧入口

**正式群聊统一工作授权入口** · 主规格

- **WHEN** 唯一成员通过群发送或兼容单聊入口处理工作
- **THEN** 唯一内部群主的直接用户请求符合单人自动工作条件时，由宿主先登记工作并取得唯一执行授权。显式发布的工作仍须在另一步骤认领。无有效群主时禁止新派工，普通成员不得发布。

### S-8d4a35f678a4cb00.dd330451e851bf87 单成员群与旧入口

**正式群聊统一工作授权入口** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 唯一成员通过群发送或兼容单聊入口处理工作
- **THEN** 唯一内部群主的直接用户请求符合单人自动工作条件时，由宿主先登记本次执行并取得唯一执行授权。显式发布的工作仍须在另一步骤认领。无有效群主时禁止新派工，普通成员不得发布。

### S-95ab30af68458a45.315bd6baabb0c804 非默认入口

**正式群聊统一工作授权入口** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群链从用户点名、串行、并行、群主路由、重试或实验兼容路径进入
- **THEN** 使用同一授权检查，既不能借点名跳过认领，也不能以任务授权取得额外发言权

### S-d7cbc24466b6b541.ffcc1102f2c5847b 外部成员运行器

**正式群聊统一工作授权入口** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 调度到不经过内置工具循环的外部成员
- **THEN** 保持原成员选择与独立上下文，要求等价的执行限制和任务通道
- **AND** 无法保证时在启动前明确报告不兼容并记录失败，不静默跳过或放行全权限运行器

### S-634ff780f435e946.0df44bb8254a3c95 正式任务变更

**群工作状态可查且与发送记录分离** · 主规格

- **WHEN** 发布、认领、交付、取消、失败、确认或重新开放发生
- **THEN** 群历史的过程详情与工作查询反映同一任务编号、执行人和状态，私有工具正文不随系统事件公开
- **AND** 原 `group.task.get` 继续按发送标识查询，口头宣称不改变工作状态

### S-634ff780f435e946.40d2ed61d63e3de7 正式任务变更

**群工作状态可查且与发送记录分离** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 发布、认领、汇报、主动放弃、标完成或撤回发生
- **THEN** 群历史的过程详情与工作查询反映同一任务编号、负责人和状态。成员忙闲看实际运行，已认领不等于正在运行，私有工具正文不随系统事件公开
- **AND** 原 `group.task.get` 继续按发送标识查询，口头宣称不改变工作状态

### S-fa2441306f61c2ac.8a398acdb02d8525 已有群升级

**群工作状态可查且与发送记录分离** · 主规格

- **WHEN** 升级已有群并加载旧对话、旧实验认领和历史发送记录
- **THEN** 保留历史，继承默认白名单，不从历史内容恢复执行授权，原独立单聊行为不变

### S-fa2441306f61c2ac.55ca64b8719de776 已有群升级

**群工作状态可查且与发送记录分离** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 升级已有群并加载旧对话、旧实验认领和历史发送记录
- **THEN** 保留历史，继承默认白名单，不从历史内容恢复执行授权，单人直接请求不产生待认领条目

### S-1ffb385dbb48574e.1bcd747725c93643 认领与排队

**后台消息参加发言调度** · 主规格

- **WHEN** 成员认领成功并提交进度时其他成员持有发言权
- **THEN** 成员继续工作，消息在轮到时发布一次，无需模型再生成。失败认领不释放发言权也不发布附言
- **AND** 任务变更及用户发言无需等待，成员能主动读取最新公开消息

### S-1db5c06ecd800e68.084b6e47bca56c9f 更新和取消

**后台消息参加发言调度** · 主规格

- **WHEN** 成员更新或撤回自己尚未发布的消息，或发言前本轮取消
- **THEN** 只发布更新后的正文，撤回或取消的消息不得公开，也不得操作其他成员的队列

### S-f4c18e085d151bf1.8bf139833c69f199 工作完整周期

**Antigravity 在正式群聊遵守现有工作授权** · 主规格

- **WHEN** 同一成员在未认领、正式认领、交付撤权三个阶段尝试写文件
- **THEN** 仅授权有效且工具可用时产生写入，其他阶段保留既有拒绝语义，合法调查豁免、提议、群内沟通和交卷保持可用，另一成员不能借用授权

### S-ebbfdbd2dc6d196a.df3b2efab38fa7ed 懒加载、漏交卷和连接故障

**Antigravity 在正式群聊遵守现有工作授权** · 主规格

- **WHEN** 工具延迟加载、模型未交卷或本轮工具桥断线
- **THEN** 通过实际连接与调用证据区分三者，不因首屏没列出工具而提前失败。目录可用但漏交卷走原有纠正预算，连接故障先在未投递边界恢复，确实不可用时报告受影响的步骤，不重复派工或撤销群主

### S-1c0c31c56c88edfe.49d6601ad9364c0f 跟随与关闭能分别读回

**成员覆盖与结果可辨认** · 主规格

- **WHEN** 用户先选择支持的关闭选项，再恢复跟随
- **THEN** 关闭写空字符串，恢复跟随按更新协议清除覆盖，未编辑时省略。每次重开按生效值区分，目标不支持的选项不可选

### S-ef1169cd0277db5e.f1119c42f44d0f7d 诊断权限

**成员覆盖与结果可辨认** · 主规格

- **WHEN** 用户查看成员执行信息或展开原始数据
- **THEN** 正常阅读无需解析 JSON，诊断仅向原有权限允许的视图提供，不向公开时间线泄露成员私有信息

### S-8144736906671b01.ad70bcd04147801a 从群资料建立子群

**按意图管理群协作** · 主规格

- **WHEN** 用户开始创建子群
- **THEN** 按父群和模板建议名称，提交前展示主持方式、创建者读写与委托范围、实际工作目录和共享影响。取消不创建群或授权

### S-bf5140bc7425b7b4.09297cb79b1fda27 移动或授权

**按意图管理群协作** · 主规格

- **WHEN** 用户展开其中一项或使用只读手机视图
- **THEN** 仅显示所选操作必要字段，核心重验防环和授权范围，移动不隐含授权，手机保留允许的导航和只读进度

### S-a5d5ec02e0c74550.3b28f48017490ee2 缺少有效上下文窗口

**失败邀请不产生群成员历史** · 主规格

- **WHEN** 普通网关模板既没有正数目录窗口也没有有效的模板回退值，用户尝试添加该成员
- **THEN** 请求提示窗口配置问题，完整名单和重开后的成员记录均不变，原名仍可用于后续有效邀请

### S-c7f1cde04a504553.86ba0112b49b4806 同名历史和失败邀请并存

**失败邀请不产生群成员历史** · 主规格

- **WHEN** 群中已有一位正常移除的成员，用户先用错误模板邀请同名成员，再修复模板并重试
- **THEN** 原移除记录保持原 ID、移除时间和历史归属，失败操作不增加任何成员，只有成功重试创建一个新的活动成员 ID

### S-5cb41e4f0e89d0c6.f0ce54bda89f66e4 查回先前的审查轮

**已跟踪的群发送可独立核对执行证据** · 主规格

- **WHEN** 群里先派审查 A，再派纠错 B，两次发送交错执行或排入同一链；B 完成后及重启核心后分别查询 A 和 B
- **THEN** 每份结果都只含自己触发的路由、成员、回复及工具证据，包含可区分的终态；各页无串单、重复或遗漏。公开证据排除成员私有消息和私有工具正文

### S-2fdd34093b345532.5f6052a79b164fa8 点名、重发与中断

**已跟踪的群发送可独立核对执行证据** · 主规格

- **WHEN** 带标识的纯点名没有用户消息序号，或客户端以相同标识及相同载荷重发，或核心在派工被接受后意外退出
- **THEN** 点名结果仍可按标识查回；相同重发只对应原任务，载荷冲突沿用既有拒绝规则；重开能区分未完成中断与已持久化终态，并保留可用证据

### S-64ec3222657f5574.6abf601f136e1886 旧回执和未知标识

**已跟踪的群发送可独立核对执行证据** · 主规格

- **WHEN** 读取升级前缺少逐步证据的回执，或查询从未受理的标识
- **THEN** 分别返回已有状态及证据受限标记，或 unknown；两者均不得用群里最近一次执行填充缺失结果

### S-7a70626bf8cb3d85.de3a32081596db21 已受理的触发在起跑前被取代

**已跟踪的群发送可独立核对执行证据** · 主规格

- **WHEN** 执行器连续吸收 A、B；B 取代 A 的触发时 A 尚未启动群主路由或成员步骤，且无待执行工作
- **THEN** A 保留受理记录并可立即查到终态 `superseded`，路由、成员步骤、工具和交付均为空；B 的实际工作仅归 B。在 A 的等待期限内已发生取代时可直接结束等待

### S-9370834b2af00b32.e2d52bfec7064bda 先前成员的结果晚于下一次发送

**已跟踪的群发送可独立核对执行证据** · 主规格

- **WHEN** A 的成员已起跑，B 被接受后，该成员才完成工具调用并公开回复
- **THEN** A 的工具、公开回复及由此回复实际触发的步骤均按其来源归 A；B 只含自身触发的工作。任一派工的完成不取决于另一派工的成败

### S-f246cdf6a5e4f2fb.f5a3d6239171a378 失败步骤手动恢复并跨重启读回

**已跟踪的群发送可独立核对执行证据** · 主规格

- **WHEN** 同一次派工有成功成员和可重试的失败步骤，操作者通过既有步骤入口重试该失败步骤
- **THEN** 受理重试后任务状态为运行中。步骤以同一 stepId 保留新旧 attemptId，任务依每一步的最新结果结算。重试成功且无其他失败时本次派工为 completed；仍有失败则为 failed。重启后可读回这次结算和两次尝试，`send.status` 保留原发送回执。若重启发生在重试仍在执行时，任务为 interrupted 并保留此前已提交的证据

### S-0ad6f51646ad10fb.9840734fc437b98f 内部群主与外部创建者

**成员面板直接展示外部参与者** · 主规格

- **WHEN** general 从父群参与由唯一内部成员 general2 主持的子群
- **THEN** 打开成员面板即见两人各自身份，general2 是唯一群主和本地回复者，general 的行可展开查看读取、发言和委托权限
- **AND** general 不显示本地占用状态，不能在子群编辑来源模板、查看私有上下文或选作本地回复者

### S-3c6decc755294108.18ead1ca8129fe06 转让、撤销与受限来源

**成员面板直接展示外部参与者** · 主规格

- **WHEN** 群主已转给外部参与者，或该参与者在转出群主身份后被撤销
- **THEN** 对应列表同步唯一群主标记和可用操作，已撤销的人从当前名单消失，既有署名保留
- **AND** 来源不可见时不泄露其名称或链接，只读端不能操作转让或撤销

### S-07b8fd3263c47bd5.3165409b8ccefbc7 同名与排队发言

**子群成员可以点名外部参与者** · 主规格

- **WHEN** 成员明确选中一名外部参与者，发言排队期间此人被撤销后同名重新加入
- **THEN** 原参与 ID 已失效，不通知同名新身份。只有发布时仍有效的明确收件人收到事件，撤销或取消的发言不触发通知

### S-2584304ad317b9cf.118546b41e7a0287 普通提及

**子群成员可以点名外部参与者** · 主规格

- **WHEN** 普通正文、引用、工具结果或过程记录包含外部成员名字或类似点名的文字，但未选择收件人
- **THEN** 不产生跨群提醒或模型唤醒

### S-106e10c7f39174b9.aa2737b47006da5d 点回刚发言的成员

**定向派工说明送达接手成员** · 主规格

- **WHEN** 甲刚汇报交付，群主退回并在同一次主持中提交修改说明、点名甲
- **THEN** 有可用轮次且甲符合接手条件时，甲直接获得一次接手机会，输入包含该说明和对应工作，无需先让群主再说一遍
- **AND** 普通消息仍不让作者回应自己，定向接手与同一成员本次正常反应合并，遵守串并行、忙闲和群主等待规则

### S-106e10c7f39174b9.b5b2e7966c8b61db 点回刚发言的成员

**定向派工说明送达接手成员** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 甲刚汇报交付，群主对未结束工作提出修改说明、点名甲
- **THEN** 群主路由用 continueWork 引用该任务，甲仍持有该任务且允许继续时，直接按原任务调度一次，输入包含本次说明和原工作，无需再次认领。持有任务本身不算忙碌，也不触发额外调度
- **AND** 普通消息仍不让作者回应自己，定向接手与同一成员本次正常反应合并，遵守串并行、忙闲和群主等待规则

### S-b5960b81b24b39c1.705c43d5eb0ea466 触发位置与可见内容分开

**定向派工说明送达接手成员** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群主的已提交派工说明晚于原触发消息，接收成员使用网关模型或外部执行器
- **THEN** 实际输入能读到本次获准说明一次，以及合法附件引用。折叠、压缩和既有上下文复用均不得吞掉说明
- **AND** 原触发保持不变，群主仅点名且未提交正文时不得伪造消息

### S-a957628fd2e6d9fd.7fc51dc2ccdafb1e 交错发送与可见边界

**定向派工说明送达接手成员** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 另一发送、私有工具记录或入群前消息与本次派工交错，或成员已有在途步骤
- **THEN** 仅按本次交接补齐可读内容，不抬高全群读取位置，不泄漏无权读取的内容，不改写已发请求，也不丢失后续应读取的消息

### S-719be474a037673f.e1eb069a0f96c17a 无需再次交卷

**群聊自动等待和收尾** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 该次答复已由获准入口实际送达，或自愿成员正常结束且没有必须处理的事项
- **THEN** 无需额外模型轮或空工具调用。保留实际发言和步骤归因，不凭空追加消息、路由或费用

### S-7b1b04a906a39bd6.3320429f94dc9ee4 仍有责任

**群聊自动等待和收尾** · 主规格

- **WHEN** 仍有尚未回答的用户问题、未处理的点名、待选人、待领、在执行、退回、待验收或排队未确认的工作
- **THEN** 核心保留对应义务并按原流程处理，不能报已完成。未解决的错误、截断、失联、非法交卷或异常空响应不得判为正常沉默

### S-7b1b04a906a39bd6.d1056799cc73a008 仍有责任

**群聊自动等待和收尾** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 仍有尚未回答的用户问题、未处理的点名、本次明确的接手安排、在途操作或尚未投递的队列消息
- **THEN** 核心保留对应义务并按原流程处理，不能报已完成。未解决的错误、截断、失联、非法交卷或异常空响应不得判为正常沉默。仅有待认领或已认领工作不阻塞收尾，不产生额外轮次或请求错误

### S-7413787d1b0440ac.8655f1c708a3ad88 后台等待让出发言权

**群聊自动等待和收尾** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 命令或视频已受理，本成员仅需等待结果
- **THEN** 宿主等待原作业，允许其他成员和新提问继续。结果只通知获准的原成员，同一结果不会再次激活已经完成的交付

### S-52ac0daa2d78ab9c.11edd7eff1ca7512 同一交付经多个入口到达

**群聊自动等待和收尾** · 主规格

- **WHEN** 同一发送、成员、交付版本或原作业的同一交付意图经附言、终态工具、重连或队列确认重复到达
- **THEN** 同一投递最多产生一条公开结果，保留真实回执和重复尝试。不能按文案或附件相同跨请求合并，用户要求重发、新版本、独立问题、风险和更正可正常发布

### S-52ac0daa2d78ab9c.b2aa97956e9f9c65 同一交付经多个入口到达

**群聊自动等待和收尾** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 同一发送、成员、交付版本或原作业的同一交付意图经公开汇报、终态工具、重连或队列确认重复到达
- **THEN** 同一投递最多产生一条公开结果，保留真实回执和重复尝试。不能按文案或附件相同跨请求合并，用户要求重发、新版本、独立问题、风险和更正可正常发布

### S-b7a3a98d9cadef62.c2c529c37855ddc5 成员把派工当成用户回复

**群聊总视图按发言用途收起公开协作内容** · 主规格

- **WHEN** 成功发布工作的步骤同时发出分工清单并标为 user，成员又发了认领、提交和独立交接，收尾步骤确认这些工作并实际送达公开答复，答复未标用途
- **THEN** 默认主线显示该收尾答复一次。已关联的分工及交接在同一过程内保留原文。没有用途标记不导致全部过程在终态回到主线
- **AND** 仅变更 user 或 group 提示不能把过程提升为交付或压下可靠结果。新旧工具调用均可省略提示

### S-b7a3a98d9cadef62.e5026a9c7953d20f 成员把派工当成用户回复

**群聊总视图按发言用途收起公开协作内容** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 成功发布工作的步骤同时发出分工清单并标为 user，成员又发了认领和独立交接，收尾步骤实际送达公开答复，答复未标用途
- **THEN** 默认主线显示该收尾答复一次。已关联的分工及交接在同一过程内保留原文。没有用途标记不导致全部过程在终态回到主线
- **AND** 仅变更 user 或 group 提示不能把过程提升为交付或压下可靠结果。新旧工具调用均可省略提示

### S-53a87b23fd2381a6.69c3ce9d125cee2d 普通讨论及并发提问

**群聊总视图按发言用途收起公开协作内容** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 同群另一问题仍有工作，当前成员进行无关讨论，或用户在工作中又提问
- **THEN** 独立讨论和用户原话保持可见。已用 `answeredSeq` 回答追加问题的原文仍在主线，两个问题可定位同一序号。不能按全群工作状态折叠其他对话

### S-98bc5eaae0e25f7f.660c7947efa08799 提醒、点名和实际影响优先

**群聊总视图按发言用途收起公开协作内容** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 工作中有用户点名或指定回答、明确索要的交付材料、交付附件、真实失败、风险、阻塞、纠错或需要用户决定的事项
- **THEN** 有明确请求关联的答复、附件、可核验的重要状态与操作在三种模式中均可见。与已知重要内容混合时保留整条。普通发言不得伪造权限操作或告警
- **AND** 已恢复的尝试仍可在过程追溯。未解决的影响不因另一项成功消失

### S-432b016aeffc0f4f.3b33e6c8cbcb552e 成员主动提醒

**群聊总视图按发言用途收起公开协作内容** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 成员在原发言中单独上报问题、风险或纠错，宿主能验证来源步骤和关联对象，但不能证实其陈述
- **THEN** 在原提问旁合并显示一处带作者的成员提醒，展开可读全部原文。不得将自填正文直接置顶、自动生成阻塞状态或冒充系统决定。纯文本或自报 user 均不得自行取得提醒权限

### S-922226c95990ef67.72f7254390d4470c 排队、改稿和撤回

**群聊总视图按发言用途收起公开协作内容** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 执行成员修改、撤回或延迟发送协作发言
- **THEN** 沿用来源步骤与工作版本，仅对实际送达的最后有效稿计算展示。改稿须重新校验提醒，缺失时不沿用旧标记，真实未解决状态仍然可见。撤回、沉默或未确认送达不生成虚构原文

### S-8aa2ab54fca959c8.7d72341235e68cb5 单人群或多人群完成工作

**工作交付按有效验收和公开投递展示** · 主规格

- **WHEN** 一人自行领取、提交并确认，或群主确认多个成员的工作后给出公开回复
- **THEN** 核心依据确认和实际答复关联展示对应结果。一份答复覆盖多项时只显示一次，每项都能定位原件。无需额外一轮发言。没有被覆盖的独立交付和附件仍可见

### S-f3595d96992dbb8c.ff6f644bd5916a09 验收步骤同时回答别的问题或继续派工

**工作交付按有效验收和公开投递展示** · 主规格

- **WHEN** 某次尝试确认甲后，其公开序号回答了其他提问、继续安排成员或发布乙，或只有路由决定
- **THEN** 不把该序号直接认定为甲的最终交付。追加答复保持可见，混合内容有歧义时整条保留，甲按已确认版本独立查找公开交付。不能把另一尝试的确认和回复拼接

### S-438c33fb13b2c044.adcdfa6c19158dc4 没有收尾答复或证据不完整

**工作交付按有效验收和公开投递展示** · 主规格

- **WHEN** 群主沉默、收尾仅为交接、只有附言承载结果，或原记录缺少唯一可靠关联
- **THEN** 已确认交付有公开原文时展示原文。无法确定时保留可见候选并说明结果未能确认。没有答复时如实显示状态，不得把工作结清或摘要当成回答

### S-e561d89f220152de.e8d80529aff5256e 重开、迟到、取消和部分失败

**工作交付按有效验收和公开投递展示** · 主规格

- **WHEN** 工作被退回、重开、接管、取消或删除，旧版交付迟到，或多项中只有部分成功
- **THEN** 按提交和确认事件序号定位版本并重算，过期结果不可冒充当前交付。多项共用答复时仍保留未重开项的原件，标明覆盖范围并使旧合并摘要失效。保留已完成部分、原过程和未解决影响。通知失败与工作失败分别说明，不重放操作

### S-27ce246b38022096.45d9909497f50f14 展开与定位

**用户可还原完整协作时间线** · 主规格

- **WHEN** 用户展开过程、查看摘要来源、从成员上下文或 CLI 定位一条收起的发言
- **THEN** 一次操作即可读到有权查看的原文、作者、时间、附件和引用。每个提问只有一个过程入口，任何原序号的正文在当前视图至多展示一次。普通单答没有空入口。定位不改变长期偏好

### S-6ca462073f87cca5.de6b0afb6e21d266 历史、分页与降级

**用户可还原完整协作时间线** · 主规格

- **WHEN** 消息跨页、重连、旧版缺字段、身份变化或过程无法加载
- **THEN** 根据完整且获准的记录计算相同结果。缺关联或无法展开时保留可读原文，提供适用的重试入口。同文不同序号都能读到，旧消息不改写。原「精简显示」偏好映射为默认，不视作生成授权

### S-6d12ad314fd964dd.29f9e97986eb9ac1 首次启用和历史按需生成

**精简阅读使用独立且获准的交付摘要** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 用户选择精简，查看范围后取消或确认
- **THEN** 取消无请求。确认后只为该阅读者在该群精简模式中新完成的有效交付按授权生成，历史只读缓存或按条明确生成。离开精简后不再自动生成。查询、翻页、重连和切换本身不触发付费请求

### S-954e831d15a04d0c.c52b46a099fd56d0 等待收尾后再生成一次

**精简阅读使用独立且获准的交付摘要** · 主规格

- **WHEN** 已确认交付，收尾答复或相关待发消息仍未完成，或确认早于本次授权及精简模式生效
- **THEN** 暂不自动调用。只为授权后新确认、步骤和队列已结清、结果关联唯一的有效交付版本自动生成一次。不会先为提交附言生成、稍后再为同一版本收尾答复生成

### S-954e831d15a04d0c.605013ecd86c2f6b 等待收尾后再生成一次

**精简阅读使用独立且获准的交付摘要** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 已送达交付，收尾答复或相关待发消息仍未完成，或送达早于本次授权及精简模式生效
- **THEN** 暂不自动调用。只为授权后新送达、步骤和队列已结清、结果关联唯一的有效交付版本自动生成一次。不会先为过程汇报生成、稍后再为同一版本收尾答复生成

### S-3f12b00729e580f2.695063af06b1f4d0 可核对的短版

**精简阅读使用独立且获准的交付摘要** · 主规格

- **WHEN** 已授权的原问题和有效公开交付文字可以安全发送，摘要成功
- **THEN** 独立标明「AI 摘要」并可查看对应原件，保留重要状态、作者来源、附件和操作。摘要不得冒充成员发言、改变原文或参与群聊调度、工作验收、消息历史、跨群投递或模型压缩
- **AND** 不发送无关消息、私有过程、工具原始记录、附件内容、凭据或未经许可的跨群内容。无法安全排除受限内容时不调用

### S-3f12b00729e580f2.5a0480bbdef8c53b 可核对的短版

**精简阅读使用独立且获准的交付摘要** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 已授权的原问题和有效公开交付文字可以安全发送，摘要成功
- **THEN** 独立标明「AI 摘要」并可查看对应原件，保留重要状态、作者来源、附件和操作。摘要不得冒充成员发言、改变原文或参与群聊调度、工作决定、消息历史、跨群投递或模型压缩
- **AND** 不发送无关消息、私有过程、工具原始记录、附件内容、凭据或未经许可的跨群内容。无法安全排除受限内容时不调用

### S-be7ad09d0af6fcac.70daa92c7cdb83b0 请求失败、授权变化或旧结果迟到

**精简阅读使用独立且获准的交付摘要** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 摘要未就绪、不可用、生成失败、来源或目标版本变化、权限收紧或已有请求重复到达
- **THEN** 当前有权查看的结果原文仍可读。失败不否定交付。阅读者身份由受信连接确定，无法核验时禁止摘要。展示缓存独立于成员压缩存储，按身份和授权范围隔离缓存，相同有效输入合并请求，过期或越权结果不可显示。不自动切换服务、重试或重复计费。目标改变须重新确认。用户主动重试只重做摘要

### S-2a855eab558568c6.fad3250a37dd3a47 交棒、并行和待发消息

**阅读偏好不参与群聊调度和授权** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 成员认领后转入后台、其他成员接话，用户切换阅读模式
- **THEN** 实际发布的原文即时按原序进入全部消息，默认和精简同步更新过程或主线。原有认领、交棒、后台执行和队列顺序不变。成员通过原投影与 `group_read` 按权限和原游标读取完整公开消息。展示内容不能替换真实协作上下文

### S-5ab567dd39e54b08.39ba3e8b077f93a1 无公开播报的验收与跨群交付

**阅读偏好不参与群聊调度和授权** · 主规格

- **WHEN** 过程正文全部收起，群主处理待领、待验收、失败或重开工作，或有外部参与者
- **THEN** 调度照常，不能增加必答轮次、强迫沉默、取消交接或扩大权限。外部参与者按原规则取得交付，摘要和阅读偏好不会传到其他群

### S-c33004582eff1566.3ef4e3eb82392181 无进展时收尾

**群成员在工具受阻后继续答复** · 主规格

- **WHEN** 相同有效权限和资源版本下成员重复已确定失败的操作，更换调用 ID 或轮换相同失败都未取得新进展
- **THEN** 阻止重复操作。仍需回答且无法推进时仅提供一次符合当前身份的收尾机会，保留必要的失败交接，遵守后台等待与发布约束。合法答复可说明限制，不得自动重放或代写公开内容

### S-d9d0c80c7cbd29f8.42f05c849126a426 正常进展不中断

**群成员在工具受阻后继续答复** · 主规格

- **WHEN** 成员修正参数、更换可行手段、取得新授权、取得新一页证据，或已有任务正在等待结果
- **THEN** 按实际进展或等待状态处理，不因累计工具数、时长或其他成员的失败提前收尾

### S-94ecd7af1045537a.8d84fe63eaccaded 最终没有有效答复

**群成员在工具受阻后继续答复** · 主规格

- **WHEN** 工具受阻后的专门收尾仍未产生有效交付
- **THEN** 停止自动请求，保留真实未完成状态、独立原因与既有成果。界面在对应消息旁只说明一次影响与可用操作，历史重开一致。不得虚报发言纠正耗尽，公开视图不得暴露私有参数或底层错误

### S-0a2e6a040b4a62d3.4383d66a705022b3 单人群执行受限工作

**任务事件与成员公开发言分开** · 主规格

- **WHEN** 唯一成员需要发布、随后认领、提交和验收工作
- **THEN** 不要求对自己播报交接，任务事件本身不构成公开回答。发布与认领仍分属不同调度。无进度发言时系统仍须调度并完整结清，不能以沉默跳过交付

### S-0a2e6a040b4a62d3.e7a210246b3d4917 单人群执行受限工作

**任务事件与成员公开发言分开** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 唯一成员需要发布、随后认领并处理正式工作
- **THEN** 不要求对自己播报交接，任务事件本身不构成公开回答。发布与认领仍分属不同调度。没有进度发言不影响正常调度，不能以沉默跳过交付

### S-ba4ce96ce2fa66e5.907245667422921b 跨群提交和署名

**任务事件与成员公开发言分开** · 主规格

- **WHEN** 外部参与者发言，或外部群主主持时成员提交附言
- **THEN** 作者与外部来源在界面只标一次，模型上下文保留来源。交付已公开或已排队时不再要求重复汇报；未能送达时明确区分交付与通知，保留实际投递状态

### S-070f50ef7f783310.17f8a466bbd2867f 并行、部分失败和点名

**任务事件与成员公开发言分开** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 甲已答复，乙未回复、执行失败或遇到可恢复的暂停
- **THEN** 对应提问旁仅说明尚有影响的状态、涉及成员和可行下一步。点名未获回应不显示协议字段。查看工作可定位失败对象，操作受当前权限与步骤状态约束，不能重跑甲的结果

### S-00f5a3dbff18bf00.98afe3e0ef918353 升级和重新打开

**任务事件与成员公开发言分开** · 主规格 / simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 群中既有旧版工作消息、普通用户引用同样格式的文字，又有新事件和重试
- **THEN** 原消息仍可逐条查看，不凭前缀、正则或相邻位置删除、合并或遮挡正文。重开后过程保持归属，公开详情不包含原本不可见的工具参数、内容和诊断

### S-ddf549d76c15b3d6.f099fd6804897b02 未指定方式的资料审查换法完成

**按必要成果区分工作失败和辅助尝试** · 主规格

- **WHEN** 工作未指定检索方式，执行者定位文件失败，随后在同次授权下直接读到所需资料并交付报告
- **THEN** 提交及有权确认均可进行，原失败可查，不要求按错误参数重试，群结果不得仅因该尝试失败

### S-199f65612130238f.8707182aa2a8eaed 成果相同的文字约定

**按必要成果区分工作失败和辅助尝试** · 主规格

- **WHEN** 一份审查仅增加显式文字成果约定，其余有效操作均相同
- **THEN** 系统额外核实对应正文交付，其他操作的必要性与恢复判定不变。无业务操作要求且没有业务尝试的讨论仍可正常提交

### S-0fa4109b22daa055.ab4b15a0c9e0a56f 全部失败不能伪装成文字交付

**按必要成果区分工作失败和辅助尝试** · 主规格

- **WHEN** 已尝试的业务操作全部失败，只剩发言、查状态或文字提交，即使发布者显式要求附上文字
- **THEN** 不能据此把业务工作交卷为成功，保留说明受阻、补做或报告失败的入口，不吞掉真实答复

### S-2899d942eb476996.2233e19460da2567 关键要求和未知影响不能豁免

**按必要成果区分工作失败和辅助尝试** · 主规格

- **WHEN** 指定搜索方式未成功、仅成功读取无关目标、注册失败、异步作业未完成、私有成果未交付或可能改变外部状态的调用结果未知
- **THEN** 缺失项仍独立阻断。未分类的新工具不得自动当作无副作用的辅助查询

### S-d2ce90e00f97cb90.e1f37e7489f442e9 多目标部分完成

**发布与回执按同一目标逐项核验** · 主规格

- **WHEN** 同一工具要求处理两个不同对象，只处理其中之一
- **THEN** 执行者可在授权内识别仍缺哪一项，群主与 CLI 可区分互换完成对象后的差异。不能只显示同名的已有和缺失操作，不能外泄原始路径、参数或凭据

### S-ed328068abac5092.f1e1551925f8c27e 批次拒绝后纠正

**发布与回执按同一目标逐项核验** · 主规格

- **WHEN** 一批调用在预检时整体被拒，后续合法操作完成原来要求的目标及方式
- **THEN** 保留原批未执行事实，未执行项自身不能证明成功，也不要求无效工具另行执行成功。未补齐目标和权限限制仍有效

### S-59223f324cd3c801.5e379cb57e104614 自动办理中的读取恢复

**发布与回执按同一目标逐项核验** · 主规格

- **WHEN** 单人自动工作中的受支持非豁免只读操作失败，后续独立响应在有效授权内用相同输入成功，包括原生音频和视频读取
- **THEN** 该读取可按同一恢复规则核实，同批并发结果不能冒充后续恢复，仍核对必要文件和媒体交付

### S-45a586fe67a0c9d3.dea2a6071211bd72 资源身份与恢复

**发布与回执按同一目标逐项核验** · 主规格

- **WHEN** 同一目标的合法不同表示、相同路径的不同版本或不同服务产生回执
- **THEN** 仅在可证明同一资源、同一有效执行及必要方式满足时承认恢复。旧执行、旧服务代次和无关回执不得抵消失败

### S-4178a7c789d20b63.d0c0c672ea3df73f 外部主持者发布

**发布与回执按同一目标逐项核验** · 主规格

- **WHEN** 获准的外部群主为子群工作指定必要读取目标
- **THEN** 工具目录允许表达该条件，工作保存和核验不丢失条件。无权发布者仍被拒绝，不增加跨群读取权限

### S-41aa59a8c4ba54a3.71c7eca8eae08f20 未补齐时重复交卷

**同一工作判据贯穿补交和最终结果** · 主规格

- **WHEN** 未改变证据、内容或缺项就再次提交
- **THEN** 返回可处理的原因，复用无进展恢复机制，不形成无界空交、重复成功发言或重复工作事件。新增有效依据后可重新判断

### S-5c6c463eff4aa508.b3acd0cc9e016c6f 确认时版本过期或部分工作失败

**同一工作判据贯穿补交和最终结果** · 主规格

- **WHEN** 交付后换任、重开、撤权、成果失效，或同一请求其他工作真实失败
- **THEN** 确认时重新检查当前版本和权限，过期交付不能通过。工作与请求按实际终态汇总，保留部分已完成成果，不追改历史终态

### S-6caf8cee473c662c.6caf7c667a6f55c0 多人并行更新与逐项回包

**成员名单在后台更新期间保持布局稳定** · 主规格

- **WHEN** 同一群多个成员运行，事件连续到达且快照依次返回
- **THEN** 已有有效快照的成员不集体闪回加载占位。成员相对列表的位置、下方外部参与者区、当前滚动锚点及未失效控件的焦点保持稳定，运行提示和占用数据仍按实际变化更新

### S-7efae07ddfcb82e2.0d55b2a195bb6197 空值、错误和重试

**成员名单在后台更新期间保持布局稳定** · 主规格

- **WHEN** 新成员尚未加载、有人从未发言、实际占用为零、某人读取失败或单独重试
- **THEN** 各状态按既有口径区别展示，环及占位占据相同布局空间，错误可在原入口重试。其他成员不重置，失败不能伪装为零占用或仍然成功

### S-0f2412f4cc110d75.5c9ec087e6b90c7c 真实布局变化

**成员名单在后台更新期间保持布局稳定** · 主规格

- **WHEN** 用户展开设置、改变可用宽度或群成员增删
- **THEN** 允许内容按真实需要重排，不裁掉名称、设置、错误与只读历史入口。随后单纯快照变化不反复推移名单

### S-8fef4c8b17751f38.5e28db3e9cf29d42 单人重试与群刷新交错

**按成员隔离刷新结果并保证更新可达** · 主规格

- **WHEN** 单人重试、连续后台刷新、慢响应和失败交错，新响应先于旧响应返回
- **THEN** 过期响应不覆盖新值，成员不会因刷新中断永久停留在加载中，末位成员和群协作信息仍能显示实际结果或可处理的错误

### S-0b8b2cf780ecb850.5c8308aba5bef5ac 切群或失去可见性

**按成员隔离刷新结果并保证更新可达** · 主规格

- **WHEN** 切换群后切回、核心重启、成员重建、移除或可见权限改变，旧请求随后完成
- **THEN** 不得显示失效的快照、用量或详情，保留授权范围内的历史信息。同名身份不混用，外部参与者不获得内部快照

### S-c551813674b9ba07.4897b6ba67c60fea 群级重载失败时尚有旧运行标记

**按成员隔离刷新结果并保证更新可达** · 主规格

- **WHEN** 旧群摘要处于忙碌或含一个或多个运行成员，后续群列表或消息重载失败
- **THEN** 保留仍有效的已加载内容并显示错误，不能仅凭旧摘要启用取消或继续宣称成员运行。同群新的有效运行事件仍可更新状态。仅单人快照失败不得影响其余有效的运行信号

### S-c601387c6ed1456f.3459e2c3fff03a90 取成员视图返回最后一次真实发出的上下文

**群聊 RPC 面** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 成员甲发过请求，重启后客户端调用 group.view 指定甲
- **THEN** 返回的快照 `messages` 与该轮实际发出的投影逐字一致（含归属前缀），`windowTokens` 是「甲」自己实例的窗口

### S-c866273522050dd4.a21afc437baa5cba 从未发出请求的成员显示占位

**web 组视图** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 某个成员从未发出模型请求，用户在该成员视图里选中它
- **THEN** 真实上下文区域显示显式占位、环不渲染（与既有“没有快照不画环”一致），不把空数据画成 0

### S-8dad0ede29ad5dd4.fd2a90d3a81c6d0b 换群主模板仍保留原身份历史

**群主与发言路由** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有停链级联处理，新实例按新配置执行，保留所有历史及摘要，禁止将换模板作为重新摘要的理由

### S-e251dd616b64f815.cede5c59eb008259 发言直接结束循环

**成员私有事件覆盖所有群控制操作** · preserve-lossless-agent-history (ADDED)

- **WHEN** 成员通过发言或路由工具终止该轮，或选择沉默
- **THEN** 每次提交及其参数、可得思考块、处理结果和未发布或公开消息关联可查。公开聊天不额外显示私有内容

### S-20bdda0e8aa71a54.aaf618684ed9265e 并发、撤回与跨群

**成员私有事件覆盖所有群控制操作** · preserve-lossless-agent-history (ADDED)

- **WHEN** 多成员并行、任务授权改变或子群延迟回复
- **THEN** 按执行身份、工作、尝试和跨群请求逐项核对先后与投递，不向另一群泄露私有记录

### S-30a1125d1cfaee60.f6256047dcabbece 群主只发布并选人

**正式发布成功后自动安排接手** · reliable-group-work-dispatch (ADDED)

- **WHEN** 群主发布时选中小周，未再发通知或点名，接收步骤符合调度条件
- **THEN** 主持步骤完成后小周获得一次接手机会，实际输入含对应待领工作和获准说明。发布本身不提前结束群主步骤
- **AND** 同一次交接、正常接话、重复点名或重放合并，其他人正常的独立工作不被取消。未认领不可使用受限工具

### S-8d58c08530b61fe1.0c6b27743dc82698 同一步发布与失败交错

**正式发布成功后自动安排接手** · reliable-group-work-dispatch (ADDED)

- **WHEN** 同一步已成功邀请甲接手工作 A，随后工作 B 的发布失败，群主不再另发正文而正常结束本次失败派工
- **THEN** A 按原邀请交接，B 不产生工作或通知。记录区分真实路由与邀请。每项邀请只对发布步骤及该次开放有效，后续主持可以改派

### S-891b8285c538f19a.9d4678ccede968a6 交接条件变化

**正式发布成功后自动安排接手** · reliable-group-work-dispatch (ADDED)

- **WHEN** 已发布工作在调度前被领走、完成、撤回，或成员繁忙、离群、失去资格，或接收后未认领
- **THEN** 按当前开放版本、成员可见范围和调度资格核实，旧邀请不产生新授权。未认领的工作留在群内，保留真实原因，不循环派发
- **AND** 取消、重启及串并行恢复均不得多发同一次邀请或自行增加轮次

### S-49570cd5e6e53c70.be4e37639374c24b 拒绝后查到空列表

**发布失败后不得按已派工继续调度** · reliable-group-work-dispatch (ADDED)

- **WHEN** 发布预检或事务失败，群主查到空列表后仍试图通过发言、路由正文、点名或结束操作声称已安排
- **THEN** 不公开该成功说明，不把它注入下一成员的上下文，不因这次失败创建交接或自动认领。保留查询、纠正、停止和明确结束本次派工的途径
- **AND** 查到其他工作、提议、无关工具成功、重复请求或复用旧目录也不解除限制。原有独立工作、合法管理动作和其他发送按各自状态继续

### S-59ff0b08384f7a05.9cf2b1fcd79a9f59 同一步骤纠正成功

**发布失败后不得按已派工继续调度** · reliable-group-work-dispatch (ADDED)

- **WHEN** 群主改用单独发布，纠正参数并获得对应的正式发布记录
- **THEN** 只按实际发布的工作和接手选择继续，不重放原消息。失败保留在过程里，默认视图不重复警告。实际执行和公开交付仍按原始回执核对，群主决定不替代结果

### S-c834ccc82f737454.fd45f9950470539f 无法继续发布

**发布失败后不得按已派工继续调度** · reliable-group-work-dispatch (ADDED)

- **WHEN** 主持者选择结束本次失败派工，或按既有恢复规则无法继续
- **THEN** 默认界面只显示一处准确结果，指出哪部分没派出及可行的下一步。无工作编号也能结束，不生成虚假任务、成功回复或遗留待办
- **AND** 已有成功项不丢失。消息发送状态、工作状态和本次发布结果可分别按权限追溯。已取消、换任及结束的步骤不得影响后续正常对话

### S-879d4afa4c72d70d.fd68efb7c8c32814 普通讨论与其他成员

**发布失败后不得按已派工继续调度** · reliable-group-work-dispatch (ADDED)

- **WHEN** 正常聊天、点名讨论、成员提议、单人直接工作或外部群主在既有权限下操作，未发生本步骤的失败发布
- **THEN** 沿用原调度和授权，不因自然语言出现“安排”“完成”而阻止发言或自动创建任务

### S-f70753f4573185a5.47b3fbb0fcccefe6 持有纠正标识但提交的内容无关

**失败派工逐项纠正并保留原有交付** · reliable-group-work-dispatch (ADDED)

- **WHEN** 一批工作发布失败，随后只提交一项不同目标的工作，或以同名项替换其他未决项
- **THEN** 不得清除原批限制或称原任务已派出。原项补齐或可核实的改名成功后只解除相应限制，明确结束时保留未派出的部分

### S-c6f2097d6a85c03c.516304a6f730b10d 群主已认领又尝试发布

**失败派工逐项纠正并保留原有交付** · reliable-group-work-dispatch (ADDED)

- **WHEN** 群主在本步骤已经认领工作，后来发起的正式发布被拒
- **THEN** 不得声称新工作已经派出或据此交接。已有工作的授权、执行、交付和如实结束仍可用，不放开同轮发布

### S-a2a73a659965dc26.07358663b0a01d13 群主参数声明与实际校验一致

**group_route 合并轮工具与危险区守卫** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 读取 `kGroupRouteToolDefinition` 的 `input_schema`
- **THEN** 多人群要求 `message` 和 `members`，单人群要求 `message`。内置和外部群主的声明一致，明示无非空正文时仍须提供布尔值 `pass`。不改变普通成员工具

### S-8828ff0d6346ba1d.d950d60ffe0f487c 已明确交正文的群主漏填沉默标记

**group_route 合并轮工具与危险区守卫** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 当前群主单独调用本轮可用的 `group_route`，原始对象没有 `pass` 键，`message` 是去掉首尾空白后非空的字符串
- **THEN** 仅在决定是否发言时按 `false` 处理，保留原始参数。其余校验通过时正常发布一次，不为该缺键消耗纠正次数或要求模型重写
- **AND** 不可用的工具、无效接话人、在途操作和附件权限仍按原约束处理。不得拆开发送或先发正文。显式 true 仍不发，显式 null、错误类型和缺键且没有有效正文时不推断发言

### S-7cfcf9a5b609ff4b.eb08e290fdaf2568 无公开播报的决定与跨群交付

**阅读偏好不参与群聊调度和授权** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 过程正文全部收起，群主处理未结束工作，或有外部参与者
- **THEN** 调度照常，不能增加必答轮次、强迫沉默、取消交接或扩大权限。外部参与者按原规则取得交付，摘要和阅读偏好不会传到其他群

### S-2b269331c618bb39.dfe190f2532d54ac 跨群汇报和署名

**任务事件与成员公开发言分开** · simplify-group-tools-from-chat-evidence (MODIFIED)

- **WHEN** 外部参与者发言，或外部群主主持时成员公开汇报
- **THEN** 作者与外部来源在界面只标一次，模型上下文保留来源。交付已公开或已排队时不再要求重复汇报；未能送达时明确区分交付与通知，保留实际投递状态

### S-b5ed997ef3bed3d4.94ad4fc1c97130db 实际交付和群主操作先后不同

**交付和实际执行结果独立于群主决定** · simplify-group-tools-from-chat-evidence (ADDED)

- **WHEN** 已有公开交付但群主没做决定，或先标完成却没有公开答复
- **THEN** 前者显示真实成果一次，后者只记录群主决定，不生成回答、用户已收件或外部操作成功的证明。进度或过程事件不重复播报

### S-9a0e3b03c31c4f85.1943e41b46edc906 操作出错、部分送达或旧版本迟到

**交付和实际执行结果独立于群主决定** · simplify-group-tools-from-chat-evidence (ADDED)

- **WHEN** 多项工作共用答复，有操作出错、影响未知、投递未成功，或后续产生新版本
- **THEN** 按原请求、作者、执行、版本和投递关联原文，保留成功部分及未解决的影响。已恢复尝试留在详情。旧版本不能覆盖新结果，关联不明保留候选原文，过期摘要失效。不得按标题、承诺或对话结束推断完成或失败

### S-76e83cd11d58ca2e.8b93bf86882dd842 注册失败却声称已读取

**正式工作执行与交付依据** · verify-group-work-before-completion (ADDED)

- **WHEN** 注册或读取失败，成员声称已读取，群主决定结束任务
- **THEN** 保留实际错误、发言及群主决定，不能生成读取成功或附件已交付的事实

### S-5e147690c348b8d7.7e829630cc8968b1 部分操作成功或失败后恢复

**正式工作执行与交付依据** · verify-group-work-before-completion (ADDED)

- **WHEN** 操作只完成一部分，或有同一资源后续恢复的实际证据
- **THEN** 按执行和资源保留每次结果，后续操作不覆盖其他对象的错误，未知影响仍需核实。没有执行要求的文字答复按真实公开投递记录

### S-48f157830b29b3f3.ad1d1f2d70aa76ae 私有记录及历史

**群主按权限收到执行依据** · verify-group-work-before-completion (ADDED)

- **WHEN** 群主查看工作，存在旧验收说明、私有工具参数或入群前历史
- **THEN** 旧说明与约束按原权限留作历史，不披露私有参数。接任者仅凭必要的编号、状态和版本完成或撤回不可见的早期任务
