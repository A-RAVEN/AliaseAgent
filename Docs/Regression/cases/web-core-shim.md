# web-core-shim

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-26a1aedb0dfe5586.e63aa8b14371f069 启动无头核心

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 以无头入口启动核心进程
- **THEN** 进程不依赖桌面引擎即可运行，加载 sidecar 成功，并在输出中回显一个实际可访问的回环 URL（端口与进程实际监听端口一致）

### S-c1cbb8dc00c92739.5df60bf3b866a3fd 固定端口取自配置

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 配置文件里写 `core.port` = 9000，且启动时没有传 `--port`
- **THEN** 核心监听 9000，回显的 URL 端口是 9000（不再是 OS 随机分配的端口）

### S-c2fdc7d00d771522.2c480002db92109d 显式参数覆盖配置

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 配置里写 `core.port` = 9000，启动时传 `--port 9100`
- **THEN** 核心监听 9100，配置里的值不生效且配置文件不被改写

### S-5952b75c4459ea33.676f9c516e21cef5 显式 0 交回 OS 分配

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 启动时传 `--port 0`
- **THEN** 核心回到旧形态：由 OS 分配端口并回显实际端口（测试与调试依赖这条形态）

### S-6321f5da20ab3fc3.23dac5a79efaaf99 配置项非法时回落默认并留日志

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 配置里 `core.port` 是字符串、0、负数或大于 65535
- **THEN** 核心仍启动并绑定默认端口的同值端口，输出一行说明「取值非法已回落默认」；MUST NOT 静默无声

### S-0e1d28312cd44a27.9861f188128da649 端口被占用可归因

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 目标端口已被另一个进程占用
- **THEN** 核心以可归因的启动失败退出，消息里点名端口并给出「改 `core.port` 或 `--port`」的出路；MUST NOT 换一个端口偷偷启动

### S-9f25a89923c24ebe.95f0439026871a4d 低端口不被说成需要提权

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 用户文档与错误提示提到 `<1024` 的端口
- **THEN** 措辞是「容易与系统服务相撞、不推荐」，MUST NOT 出现「需要管理员权限」这类与 Windows 事实不符的说法

### S-cf5119e47b059969.06fb2e10f6bab0d3 空配置启动供向导

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 配置文件不存在时启动无头核心
- **THEN** 核心以空配置启动并 serve 首启向导（而非拒启动退出），web 可打开完成首启配置

### S-cbbfa03e086683f8.672b82fcd0c609af 坏配置仍可归因失败

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 配置文件存在但 malformed
- **THEN** 核心可归因失败（指明配置损坏），不静默以空配置覆盖

### S-4572599e8e1b8052.c9399f9f7ddcc70b 发布布局启动核心

**无头核心进程独立启动并回显访问地址** · 主规格

- **WHEN** 壳指定当前环境并使用清单中的核心入口从发布目录启动
- **THEN** 核心找到同一版本的 sidecar 和静态页面，使用指定环境的数据根、锁和监听端口

### S-dc18c9313b43e598.4fa03d4be57559ae 建立通道并调用方法

**WebSocket JSON-RPC 通道** · 主规格

- **WHEN** web 客户端连接 WebSocket 并发送一个带 id 的合法 JSON-RPC 请求
- **THEN** 核心返回对应 id 的 JSON-RPC 响应

### S-4cc2df6395be893c.d1a325d25d32dd33 非法输入不崩溃

**WebSocket JSON-RPC 通道** · 主规格

- **WHEN** 通道收到非法 JSON 或缺失必需字段的 JSON-RPC 消息
- **THEN** 核心返回 JSON-RPC 错误响应，进程继续运行不崩溃

### S-c415620a0dc67db1.7644f7fdd334d767 默认模板可创建并发送

**无头组合根完整复刻启动逻辑** · 主规格

- **WHEN** 无头核心以默认 general 模板创建会话并发送消息
- **THEN** 工具目录已播种、实例创建成功、send 端到端走通，不抛 UnknownToolsException

### S-2b6d7175a11a8785.877b33e55a7eb7d7 摘要存储不被静默禁用

**无头组合根完整复刻启动逻辑** · 主规格

- **WHEN** 数据库已打开时创建实例
- **THEN** summaryStoreOpen 谓词为真，摘要存储可用，而非默认 _neverOpen 的静默禁用

### S-eb06fbef95f4341c.219e87a0ea5bf0e9 发送并收到流式回复

**发送消息并流式推送事件** · 主规格

- **WHEN** 客户端调用发送方法提交一条用户消息
- **THEN** 核心经 Agent.send 处理，并按序推送流式文本事件与最终助手消息事件，payload 均带对应 sessionId

### S-edc44bfe5348d890.038bc627d41c36df 工具轮事件可见

**发送消息并流式推送事件** · 主规格

- **WHEN** 一轮回复触发工具调用
- **THEN** 核心推送工具调用事件与工具结果事件，客户端能据此渲染工具活动

### S-76a8ec8ee790f301.afb1f5012c95ac40 快照事件含完整占用数据与技能提示

**发送消息并流式推送事件** · 主规格

- **WHEN** 一轮装配产生快照且存在加载失败的技能
- **THEN** 快照事件 payload 含窗口/拆分数据（非仅 toRawJson 三键）与逐条技能失败明细

### S-e2d7639804b4084c.f6abf16d663e052a 重连后事件发往当前订阅者

**发送消息并流式推送事件** · 主规格

- **WHEN** 客户端重连并对已存在实例的会话再次 ensure
- **THEN** 后续事件发往当前 WS 订阅者，而非旧回调

### S-109d0e968fec0a54.6c13c27a5756fe31 取消在途请求

**发送消息并流式推送事件** · 主规格

- **WHEN** 客户端调用取消方法
- **THEN** 核心取消该会话在途请求，并推送流式状态收尾事件

### S-c18912a0beeb1cce.b0bbecd3d90ed3e8 整轮失败可观察

**发送消息并流式推送事件** · 主规格

- **WHEN** send 返回但整轮 failed（如超过工具轮次上限）
- **THEN** 核心推送可归因的失败事件（含原因），客户端能显示错误，MUST NOT 静默停止

### S-6aaa6cc0be8f9663.1d8527adee753f25 分页查询消息

**会话与消息查询支持分页** · 主规格

- **WHEN** 客户端以游标与页大小调用消息查询
- **THEN** 核心只返回该页消息与游标，读路径不载入整条历史（SQL limit 或 repo 计数可证）

### S-f5f0d54f9ca7fb99.3057cdc97019693a 缺页大小返回错误

**会话与消息查询支持分页** · 主规格

- **WHEN** 客户端调用消息查询但缺 pageSize
- **THEN** 核心返回 JSON-RPC -32602 错误，不套用任何隐藏默认页大小

### S-1bc2ead21daa95b8.6feb0ea0944b7b97 尾锚取最新页

**会话与消息查询支持分页** · 主规格

- **WHEN** 客户端不传游标（或 anchor=tail）调用消息查询
- **THEN** 返回最新一页（seq 最大的 pageSize 条，升序排列）与 prevCursor，而非最旧页

### S-bdcfa08e96c61b4d.a3871f1bb87624db 反向游标加载更早

**会话与消息查询支持分页** · 主规格

- **WHEN** 客户端以 beforeSeq（上一页 prevCursor）调用消息查询
- **THEN** 返回 seq < beforeSeq 的更早一页（升序）与新 prevCursor，不与当前页重叠

### S-f5db8b5ca72ebcfb.ba1fc5555c93a10d 前向兼容保留

**会话与消息查询支持分页** · 主规格

- **WHEN** 客户端以 afterSeq（anchor=head）调用消息查询
- **THEN** 行为与扩展前一致（seq > afterSeq 升序取页 + nextCursor），客户端既有路径不受影响

### S-92c88aa35ac7a7c3.4293fa266ff5bd6b 会话列表

**会话与消息查询支持分页** · 主规格

- **WHEN** 客户端调用会话列表方法
- **THEN** 核心返回顶层会话列表（不含一次性子运行记录），按最近更新倒序

### S-d1445143ca071ed1.ec433ac7dd255580 打开 web 客户端完成一轮对话

**本机静态服务与 web 客户端** · 主规格

- **WHEN** 浏览器打开回显 URL 并在 web 客户端发送一条消息
- **THEN** 页面经 WebSocket 收到流式回复并渲染 Markdown，若触发工具则显示工具卡片

### S-07818b118f2a2ed1.b41341b2b4481e97 静态服务 serve 构建产物

**本机静态服务与 web 客户端** · 主规格

- **WHEN** 浏览器请求回显 URL 的根路径
- **THEN** 核心 serve web 客户端构建产物（index.html 与资源），客户端可加载运行

### S-3b8f23650d5fff5d.6b3b65c80d319e58 sidecar 加载失败可归因

**错误路径可观察** · 主规格

- **WHEN** 无头核心启动时 sidecar 加载失败
- **THEN** 输出可归因的错误信息指明失败原因，进程不假装就绪

### S-6b97a37288fa800b.99da664d25d94c79 RPC 方法失败返回错误

**错误路径可观察** · 主规格

- **WHEN** 客户端调用一个会失败的方法（如不存在的会话）
- **THEN** 核心返回带可归因信息的 JSON-RPC 错误响应，而非无响应或崩溃

### S-1aef90bca692d4a5.a4a5d74671688f24 群聊方法注册且清单一致

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 核心启动并注册群聊 RPC
- **THEN** 每个群聊方法（含 `group.update` 与 `group.chain`）都能被调用，且 `kCoreRpcMethodNames` 与实现一致（漏注册抛错）

### S-f9bd29e8fd19b013.4da84662c3dd5f5b 会话列表带 kind、开关与上限

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 升级后列表含原单聊、多人群和待修复旧群
- **THEN** 都按原 ID 返回 kind=group，报告真实群主和修复状态，保留已有开关与上限。新建默认开启自发反应，maxRounds 默认为 null

### S-138fb5d6f3c464a6.0c4d28ba6e189369 改组开关可回读

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端调用 `group.update` 传 `reactionsEnabled: false`
- **THEN** 返回更新后的会话（该字段为 false），随后 `group.list` / `session.list` 都读到 false

### S-c44a324a8bbe88c3.289c8a35c747ac2d 改组上限与恢复默认

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端调用 `group.update` 传 `maxRounds: 6`，随后再传 `maxRounds: null`
- **THEN** 第一次 `group.list` / `session.list` 读回 6；第二次读回 null（= 产品默认），链下一次使用默认上限

### S-ce088420eb14ed26.ef737309b05b3268 改组参数非法或组不存在

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端调用 `group.update` 时一个字段都没给、`reactionsEnabled` 非布尔、`maxRounds` 非整数/越界（0、51、负数）、或 `groupId` 不存在
- **THEN** 前三类返回 `-32602`（指明字段），组不存在返回带 `groupId` 的可归因错误；组设置不被改动

### S-04d73a6aa0d969af.fc400d257cf449d2 组项带忙碌状态

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 一条反应链正在跑（或刚跑完一个成员、下一个尚未开始）时客户端调用 `group.list`
- **THEN** 该组项 `busy = true`，`runningMemberId` 是当前运行成员（成员间隙为 null）；链结束后 `busy = false`；`busy` 只作状态指示，**不构成发送拒绝**

### S-ad70c63ed5a6d617.2406fb2595626ba8 成员事件带身份

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 用户先后点名两个成员各发一轮
- **THEN** 两轮的事件 payload 都带同一个 `groupId`（等于组会话 id）与各自的 `memberId`，`sessionId` 字段保留

### S-96a3e8cbcc2d40c4.9e094a40bd7b154e 消息查询带作者与可见性

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端对组会话调用 `message.query`
- **THEN** 返回的每条消息都含 `author` 与 `visibility` 字段，私有行的 visibility 为 private-to-author

### S-28f2040413e487d2.6f55c27cd6a67ea7 查链的状态

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端在没有链、链运行中、链结束后分别调用 `group.chain`
- **THEN** 分别得到 `status = idle`（steps 空、rounds 0、stopReason null）、`status = running`（stopReason null、steps 累积）、终态（status 与 stopReason 在封闭枚举内、steps 完整）

### S-bc353744ce7df15b.416f5590c08e7ac2 发送在链结束前返回

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端调用 `group.send` 触发一条多轮反应链
- **THEN** 响应立即为 `{status: 'started', triggerSeq}`（不含 steps/rounds）；随后 `group.chain` 为 `running`，链结束后才有 `stopReason`

### S-bb69f21f7858df49.27d7df9547054ac5 链运行中再发也接受

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 一条链正在跑，客户端再次调用 `group.send` 带文本
- **THEN** 响应仍为 `started`（**不返回 busy**）、新用户消息写入；执行器吸收新触发，`group.chain.triggerSeq` 更新、`rounds` 重置；同一时刻仍只有一个成员在写

### S-8e6b43114922699d.58dd7af5d6c9029d 旧群无可用群主时拒绝启动

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 群没有有效群主，客户端发送新请求
- **THEN** 返回 owner_required，不写新消息、派工或伪造完成回执。可读取此前的发送结果

### S-552441549871e692.d8ef6c82ee8ddd39 安静态省略 speaker 返回可归因错误

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 多人组的自发反应关闭，客户端调用 `group.send` 只带 `text` 且文本里没有 `@mention`
- **THEN** 返回 `-32602`，原因指明缺少发言者（`no_speaker`），不写任何消息

### S-3d9737c61358163c.3350b643319df181 用户消息事件带 groupId 但不伪造 memberId

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 组服务为一次自发反应发送写入用户消息
- **THEN** 客户端收到一条 `user.message` 的 `agent.event`，payload 带该组 id 与消息字段；`memberId` 缺失或为 null（不伪造成员身份）

### S-a62295643163c2d1.fd6f8ed81a699a90 强制轮失败不用 turn.failed

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** `group.chain` 的 `steps` 里出现 `forced_pass` / `forced_empty`
- **THEN** 客户端**不会**收到该步的 `turn.failed` 事件；该步只在链状态的 `steps` 里可观察

### S-e275be2015074f22.652fc2cd7f0389ea steps 状态由结构化 pass 派生

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** `group.chain` 的 `steps` 分别来自 `group_react {pass:true}`、`{pass:false, message:"..."}`、`{pass:false, message:""}`
- **THEN** 对应 step 的 `status` 为 `passed`、`replied`、`empty`（强制轮对应 `forced_pass`/`forced_empty`）；不依赖正文 `[PASS]` 文本匹配

### S-12e62b6347f46ab7.4efdca5753aa27ac 链结束事件带 stopReason

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 一条异步链进入任意终态（自然停 / 达上限 / 取消 / 失败 / 无人可反应）
- **THEN** 客户端收到 `group.chain.completed` 的 `agent.event`，payload 带 `groupId` / `status` / `stopReason` / `rounds` / `triggerSeq`；`steps` 通过 `group.chain` 查询

### S-f9b7718731f4a3c3.c234c5e80691a12d 取成员视图只给本次运行内真实发出的内容

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 成员「甲」发言后用 `group.view(甲)` 取快照，成员「乙」从未发言也用同样方法取
- **THEN** 「甲」得到该轮实际发出的上下文；「乙」得到空结果（界面显示占位）

### S-c046e9a2a2136e5f.e10eb4e9f5371339 反应轮也更新成员视图快照

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 一条反应链让成员「乙」跑过一轮（实际发出请求，无论回复还是 PASS）
- **THEN** `group.view(乙)` 返回非空快照，其 `systemPrompt` 含该轮实际追加的反应提示词（`kGroupReactionPrompt` 或 `kGroupMustRespondPrompt`），不是「本次运行内没发过言」

### S-3016fd639771c018.cceae94c41551487 群聊方法失败可归因

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端对不存在的组或成员调用群聊方法
- **THEN** 返回带原因与对象 id 的 JSON-RPC 错误，进程继续运行

### S-b28c90ea2a38022f.40f564e8b527e3e9 分页语义不回归

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 客户端以 `anchor=head` + `afterSeq`、或以 `beforeSeq`、或不带游标调用 `message.query`
- **THEN** 行为与群聊引入前逐字一致（各自返回对应页与游标）

### S-b38fd96ea3c5d7ba.a78df1f72eb7ea88 单成员群发送与旧单聊入口汇合

**群聊 RPC 面与成员身份事件** · 主规格

- **WHEN** 用户在单成员群从 agent.send 或 group.send 发送新消息
- **THEN** 使用一个群成员实例和同一派工、授权、取消、回执实现。对同一 clientSendId 按原指纹去重，不得因入口变化重复执行
- **AND** 旧 session.switchTemplate 和 session.setWorkspace 适配到唯一成员及群工作区，多人时拒绝有歧义的旧写入并提示正确方法

### S-894dddd5535e8adc.3474a4f53b950d41 组内无成员运行时取消

**组会话的取消与实例路由** · 主规格

- **WHEN** 组里没有成员在运行、也没有反应链，客户端对组会话调用 `agent.cancel`
- **THEN** 返回可归因结果，reason 说明该组当前没有成员在运行（不是"查不到实例"）

### S-176925b07afec450.92b1b4442ce70f4d 取消正在发言的成员

**组会话的取消与实例路由** · 主规格

- **WHEN** 成员「甲」正在流式回复（非反应链），客户端对组会话调用 `agent.cancel`
- **THEN** 该成员被取消，响应带 `groupId` 与 `memberId`，并推送该成员的流式收尾事件

### S-74cd1ecf18674c9c.1d6d6fd4bdb46625 指定成员取消

**组会话的取消与实例路由** · 主规格

- **WHEN** 客户端带 `memberId` 调用 `agent.cancel`，而该成员不在运行
- **THEN** 返回可归因结果并指明成员 id，MUST NOT 返回静默成功

### S-2317961e92f3e6f8.82ef76e551d49ecb 取消停整条反应链

**组会话的取消与实例路由** · 主规格

- **WHEN** 反应链正在运行（成员「乙」正在流式，后面还排着「丙」），客户端对组会话调用 `agent.cancel`
- **THEN** 响应带 `reactionChainStopped: true` 与当前成员「乙」的 `memberId`；「乙」被取消，「丙」不再开始运行

### S-cc82a364e7b5b74a.1bbea298be408a7a 链在成员间隙被取消

**组会话的取消与实例路由** · 主规格

- **WHEN** 反应链刚跑完一个成员、下一个成员尚未开始，客户端调用 `agent.cancel`
- **THEN** 响应带 `reactionChainStopped: true`；链状态变为 `cancelled` 并发 `group.chain.completed`，不再启动任何成员

### S-533ca86be8687c20.4a3d7afe32991bfc 带 memberId 取消链中成员

**组会话的取消与实例路由** · 主规格

- **WHEN** 反应链中「乙」在跑，客户端带 `memberId = 乙` 调用 `agent.cancel`
- **THEN** 「乙」被取消且链停止，响应 `cancelled: true` + `reactionChainStopped: true` + 「乙」；MUST NOT 让链继续调度其它成员

### S-bfad2b852877444c.90b98df8321e30d1 带 memberId 取消链中排队成员

**组会话的取消与实例路由** · 主规格

- **WHEN** 反应链中「乙」在跑、后续还排着「丙」，客户端带 `memberId = 丙` 调用 `agent.cancel`
- **THEN** 整条链停止（「乙」的当前轮取消、「丙」不再开始），响应 `cancelled: false` + `reactionChainStopped: true` + 「丙」；不谎报「丙」被取消

### S-14ec758e690c0eb1.8827a77c9ed1ecd1 带 memberId 取消链外未运行成员

**组会话的取消与实例路由** · 主规格

- **WHEN** 反应链中「乙」在跑，客户端带 `memberId = 丁`（丁既不在链里也没在运行）调用 `agent.cancel`
- **THEN** 返回可归因「丁当前没有在运行」结果，`reactionChainStopped` 不为 true；「乙」的链继续运行

### S-d545c25afb62080b.07d6efdefa1d275d 调用后先回包再停机且锁释放

**核心优雅停机** · 主规格

- **WHEN** 客户端经 WebSocket 调用 `core.shutdown`
- **THEN** 客户端收到 `{"ok": true}` 响应（不是连接被直接掐断），随后核心停止服务、释放单实例锁并以 0 退出；用同一锁路径再启动一个核心 SHALL 成功

### S-87f6f86e3b4b88ec.ccc0969e3e7aa38b 方法与清单、两处文档一致

**核心优雅停机** · 主规格

- **WHEN** 核心启动并注册方法
- **THEN** `core.shutdown` 可被调用，Rust RPC 方法目录 与实现一致，`Docs/user-guide/web-core-shim.md` 的 RPC 表与 `Docs/user-guide/web-management.md` 的管理 RPC 表里都有它单独一行

### S-d6938fe73237e22d.670cf3a5ab29f943 停机有告警时退出码非 0

**核心优雅停机** · 主规格

- **WHEN** 停机过程中销毁 Agent 或关闭数据库抛错
- **THEN** 停机报告带上告警、日志里逐条写明，进程以非 0 码退出（不是假装成功）；壳侧把它记成「停机有告警」而不是崩溃

### S-fc3ec9780571ccc2.201408e572c35ca9 停机不破坏数据

**核心优雅停机** · 主规格

- **WHEN** 在有会话数据的情况下调用 `core.shutdown` 后重新启动核心
- **THEN** 会话与消息仍可读（正常关库路径，不是被强杀后的残留状态）

### S-5612639f1c5de2fa.a2b63e599911e984 在途发送被取消而不是被强杀

**核心优雅停机** · 主规格

- **WHEN** 调用 `core.shutdown` 时某会话正在流式回复
- **THEN** 该 Agent 先被取消（在途发送收到取消）、在途整轮被等待收尾，通道关闭前客户端收到收尾事件，随后才关服务器与数据库；MUST NOT 只置取消标志就关通道

### S-6bd3b28d1eddf541.5cd8980b9498f9eb 创建会话时指定工作路径

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端调用 `session.create {workspace: <一个已存在的绝对目录>}`
- **THEN** 新会话行的 `workspace` 等于该路径，`session.list` 读回同一个值；该会话首次发送时上下文以它为工作区（`get_workspace` 读回同一目录）

### S-37a334a0cf286c6f.137dc3be043ee0e3 非法路径不建会话

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端调用 `session.create {workspace: <不存在 / 相对路径 / 指向文件>}`
- **THEN** 返回 `-32602`，消息含该路径与原因；会话列表不新增任何行

### S-9eef012b387e388d.dae2cc4ef91b623d 切换单聊工作路径

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端对一个已发送过消息的单聊调用 `session.setWorkspace {sessionId, workspace: <另一个已存在目录>}`
- **THEN** 返回重新读取的会话（`workspace` 为新值），库中该列已更新；该实例上下文的工作区同步切到新目录（`get_workspace` 读回），下一轮请求在新区目录里干活

### S-b924cde069d04681.be3cb1b93b9bff00 切换失败不改任何状态

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端调用 `session.setWorkspace` 且路径不存在 / 是文件 / 是空串 / 不是绝对路径
- **THEN** 返回 `-32602`（含路径与原因）；`sessions.workspace` 保持原值，运行中上下文的工作区保持原值，随后一次发送仍用原目录

### S-63b82093b47cc3d9.f08ad7203a3ce13a 方法用错对象被拒

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端对组会话调用 `session.setWorkspace`，或对单聊会话调用 `group.setWorkspace`
- **THEN** 返回 `-32602` 并指明该用哪个方法；两边的库值与上下文工作区都不变

### S-537cb326b0c12fe5.2b1aa1a70c3452de 生成中与链运行中的切换被拒

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 单聊实例正在流式生成，或组内反应链 / 某成员正在运行，客户端调用对应的 setWorkspace
- **THEN** 返回可归因 busy（不排队、不中途改根），值不变；该轮 / 该链结束后再调用可成功

### S-e5b9bb60ea7d2c9d.cb214cadcc28f27b 组的切换传播到成员

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 一个含两个成员实例的组调用 `group.setWorkspace {groupId, workspace: <新目录>}`
- **THEN** 组上下文、两个成员实例的上下文都切到新目录（分别 `get_workspace` 读回），库中组行 `workspace` 为新值；下一次成员轮在该目录里干活

### S-aa3e26103ed43f16.e606e3912eb128a7 列表返回工作路径

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端调用 `session.list` 与 `group.list`，库里有设置过与未设置工作区的会话
- **THEN** 每一项都带 `workspace` 字段：设置过的为非空字符串，未设置的为 `null`（不是空串、不是缺字段）

### S-3fcfa75fee65c7d7.60a7b013c1fd34ce 方法清单与文档表一致

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 核心启动注册 RPC，并对照 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `session.setWorkspace`、`group.setWorkspace` 与 `workspace.listDirs` 都能被调用，`kCoreRpcMethodNames` 与实现一致（漏注册抛错），且三处文档表各有一行（第一列是方法名）

### S-d42ba22669c6aaf7.e017b6fb57c1cedc 列目录供文件夹选择

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 客户端调用 `workspace.listDirs`：一次省略 `path`，一次给一个同时含子目录与文件的目录，一次给一个不存在的路径
- **THEN** 省略时返回的 `path` 是核心主目录；给目录时 `directories` 只含子目录（不含文件、按名字排序），每项 `{name, path}` 的 `path` 是绝对路径，`parent` 是上级绝对路径（POSIX 根 / UNC 共享根为 `null`）；给不存在的路径 ⇒ `-32602` 且消息含该路径与原因（MUST NOT 静默返回空列表）

### S-92d86c0492fa2033.89d6a2a723846983 「此电脑」虚拟根与多盘切换

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** Windows 上客户端调用 `workspace.listDirs {path: "@drives"}`，再对盘符根 `C:\` 调用一次
- **THEN** drives 根回包的 `directories` 含本机逻辑盘（每项 `name` 如 `C:`、`path` 如 `C:\`），`parent` 为 `null` 且 `isDirectory` 为 `false`；`C:\` 的 `parent` 是 `"@drives"`（「上级」可回到「此电脑」并切换其它盘）。POSIX 上 drives 根 ⇒ `-32602` 且消息含「此电脑」；POSIX 根 `/` 的 `parent` 仍是 `null`

### S-fc276298475eb106.493b4a5ae452772b 持久化路径失效时拒绝发送

**工作路径 RPC（创建时指定、切换与校验）** · 主规格

- **WHEN** 某单聊持久化的工作目录在磁盘上已被删除，**核心重启后**（该会话的运行实例需要重建）客户端调用 `agent.send`
- **THEN** 返回可归因 `-32602`，消息含该路径与「改到一个已存在的目录」的出路；MUST NOT 静默改用缺省主目录、MUST NOT 在空工作区上下文里发出请求（不产生 `tool.call`）

### S-c7904d281f6d5cac.59db1b7810f6d89e 未配置时返回空表

**MCP 服务器状态 RPC** · 主规格

- **WHEN** 配置里没有 `mcp` 块，客户端调用 `mcp.status`
- **THEN** 返回 `{"servers": []}`，没有错误码，也没有因此启动任何 MCP 进程

### S-5719dcf82ae462db.bdcbb5ee4b6828c8 三种状态都能读到

**MCP 服务器状态 RPC** · 主规格

- **WHEN** 配置里有一个已连上的假服务端、一个连不上的服务端、一个 `enabled:false` 的服务端，调用 `mcp.status`
- **THEN** 响应按名字排序含三项：连上的 `state=connected`、`toolCount` 等于其工具数、`era`/`protocolVersion` 非空；连不上的 `state=failed` 且 `lastError` 含原因；禁用的 `state=disabled`、`toolCount=0`、`lastError=null`

### S-fd618e086865ff5e.a4e4b42acba2f958 只读不动连接

**MCP 服务器状态 RPC** · 主规格

- **WHEN** 连续调用 `mcp.status` 两次，且期间没有任何配置变化
- **THEN** 两次响应的 `servers` 内容一致（除 `lastConnectedAt` 不变），且没有新增连接/重连日志、没有新进程

### S-308f701acc316120.9539b1ef4e17a550 方法与清单、文档一致

**MCP 服务器状态 RPC** · 主规格

- **WHEN** 核心启动并注册方法，对照 `kCoreRpcMethodNames` 与 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `mcp.status` 可被调用；`kCoreRpcMethodNames` 与 `_registerMethods` 一致（漏注册抛 `StateError`）；文档 RPC 表第一列有 `mcp.status` 独立一行

### S-5543f6d8222882e4.37078f63657c60dc 单聊按会话截到对应页

**浏览器按需截图 RPC** · 主规格

- **WHEN** 单聊会话甲的浏览器在页 A、会话乙的浏览器在页 B，客户端对甲调用 `browser.screenshot {sessionId: 甲}`
- **THEN** 核心取 handle=甲，返回 `{ok:true, image, mime, ...}`，图像是页 A（甲的活跃页）而非页 B，`url`/`title` 反映页 A

### S-c40d2f02c6e0b02a.e81f25f48c12b4b8 群成员按成员句柄路由

**浏览器按需截图 RPC** · 主规格

- **WHEN** 群 G 成员 m1（handle `G::m1`）浏览器在页 A、成员 m2（handle `G::m2`）在页 B，客户端调用 `browser.screenshot {sessionId: G, groupId: G, memberId: m1}`
- **THEN** 核心构造 handle=`G::m1`，返回 m1 的页 A 图像——不是 m2 的页，也不是组 context G 的空白页

### S-ffaaad813ca267fb.7f472b4d9ce8ac76 无存活浏览器会话可归因失败（不隐式 open）

**浏览器按需截图 RPC** · 主规格

- **WHEN** 客户端对一个无存活浏览器会话的 handle（缺失 sessionId、未知/死亡 context、或已注册但从未开浏览器会话的组 context G 本身）调用 `browser.screenshot`
- **THEN** 返回可归因的 JSON-RPC 错误（含 sessionId/handle 与原因），不返回空图、不隐式开空白会话

### S-c9b5d01e274f814d.f0e483f39a661c28 方法注册与文档表一致

**浏览器按需截图 RPC** · 主规格

- **WHEN** 核心启动并注册方法，对照 Rust RPC 方法目录 与 `Docs/user-guide/web-core-shim.md` 的 RPC 表
- **THEN** `browser.screenshot` 可被调用；Rust RPC 方法目录 与 实际方法注册 一致（遗漏由兼容性检查报告）；`scripts/check_native_sources.py` 核到文档 RPC 表第一列有 `browser.screenshot` 独立一行

### S-ad60a6710cd7ce73.c25b1accc29fc44a 截图参数走配置缺省与范围

**浏览器按需截图 RPC** · 主规格

- **WHEN** 客户端调用 `browser.screenshot` 省略 `quality`/`maxWidth`，或给一个超出合法范围的值
- **THEN** 截图按配置键缺省执行（超范围回落缺省），缺省值与合法范围在 `Docs/user-guide/configuration.md` 配置键表里可查；不存在写死的魔数

### S-5fe603703912ab17.8e232849cc05c458 并发同名调用和断线

**群工具活动的实时身份与回放顺序** · 主规格

- **WHEN** 甲乙以相同局部 ID 调用同名工具，乙先结束，客户端断线期间甲发言并结束调用，随后客户端重连并补页
- **THEN** 两人的工具各出现一次，初始位置相对公开发言保持稳定；首次界面已收到的调用与回读结果合并，成员乙的模型输入中没有甲的私有工具内容

### S-8e0c65a95debb3bf.eafc5da7b0322f68 缺失历史字段和中断

**群工具活动的实时身份与回放顺序** · 主规格

- **WHEN** 用户打开只有旧私有工具行、无法确定全群开始次序的记录，或重新打开核心退出前仍在进行的调用
- **THEN** 已有私有详情仍可查看；缺少可靠次序的活动不补入总览，缺少确定终态且不再运行的活动显示状态未知，既有公开消息和分页继续可读

### S-72f9ee351aaa4a8b.3e875625e8bafdf6 先落库后丢失回包

**用户发送的稳定标识与可查询回执** · 主规格

- **WHEN** 单聊或群聊提交已在 PC 接受、WS 回包丢失，重连客户端查询并与在途的同标识重试并发
- **THEN** 查询能关联原操作，最多写一条用户消息、至多派发一轮；执行中的单聊不用等最终回复即可查到已接受；开启新连接不影响判重

### S-056a404fdfc4fcaa.d69f2c431f9a4053 纯点名及附图

**用户发送的稳定标识与可查询回执** · 主规格

- **WHEN** 只点名成员的群发送没有用户 seq，或单聊使用已上传附件的路径重试
- **THEN** 均能按标识查到同一回执；复用标识但更改发言者、文本或附件将得到冲突错误；不同会话独立核对

### S-d20190439315dd3f.7e58ac00e4aac935 未送达及核心重启

**用户发送的稳定标识与可查询回执** · 主规格

- **WHEN** 请求未到 PC 就断线，或 PC 在接受另一请求后重启
- **THEN** 前者查询为未知，客户端可用原标识安全重试；后者仍能查到原回执，无法恢复的执行返回可区分的中断状态，不因查询或重试重新运行工具

### S-843b404e3630998b.0e30d3f2273f6357 分页取得同一轮两段内容

**单聊实时事件和分页历史共享展示顺序** · 主规格

- **WHEN** 同一轮的有序展示内容分属两页，客户端先取尾页再取前页
- **THEN** 两页的信息可按原顺序合并，同一活动只有一个身份；核心只读取对应页所需的数据

### S-0689905ef78dd8e1.34b88070311a392e 旧库与既有调用方

**单聊实时事件和分页历史共享展示顺序** · 主规格

- **WHEN** 读取仅有旧消息字段的会话，或既有客户端忽略新的可选字段
- **THEN** 原有正文、工具、附件及游标仍可读取；缺失顺序的记录不会返回推测的段落

### S-29df9737680f4e0c.8d8be6fe6efc2aa9 同根重复启动

**同一数据根单核心运行** · 主规格

- **WHEN** 已有实例持锁时再启动新核心
- **THEN** 新进程在读写 DB 或清理 spill 之前即明确拒绝。

### S-7ebd5e71310d010e.1a24424dedc476af 伪造执行或使用旧接口

**群关系和跨群事件可追溯** · 主规格

- **WHEN** 客户端在普通 group.send、group.update 或管理请求中声称以另一来源实例行动，或把外群成员 ID 当成本群参与 ID
- **THEN** 拒绝伪造参数，不记录假作者或授予权限。未提供新参数的普通建群和单人群发送保持原契约

### S-7cbf7b972db1e567.e8daece8387b6733 消息刷新和故障核对

**群关系和跨群事件可追溯** · 主规格

- **WHEN** 目标群提交回复，来源端刷新、重连或读取请求进度
- **THEN** 按授权返回请求标识和真实状态，不向来源广播目标正文。诊断可关联来源执行、目标链、许可判断及失败位置。旧客户端不得误把外部群主当作待修复群主
