# 执行记录

禁止另行采集对话数据。只用配套 CLI 查原群原件，界面截图不能证明模型行为。

- 本机 UTC+8，无指定截止时间。仅执行本 change。基线 d6a2430，保留无关旧视频归档改动，不推送。唯一开发版启动前未运行，日常 1.7.0 PID 30272 和 58248 不操作。
- 前审 lossless_pre 要求修订原件写入边界、稳定摘要来源占用、旧库触发器替换、本人清理权限和独立验证顺序。逐项核对后采纳，见设计末节。代码搜索确认 openai_transport 当前仅供 Kimi 搜索，按真实工具边界验收。手册同步核对 3551 个不同类型编号，非已执行数。原群 C1 仅有既有定位，不重评。
- 全量技能对旧群无删除权。用户本人清理前不得擅自执行 6.3 及其后的清理后重测。继续其余独立项。禁止无人值守要求任何登录、手机、另采和外发。

## 独立的开发版重启核验 V2

read_prompt、read_rubric 在实施前独立审题和判据。采纳两人关于标签边界、时间精度、首轮多次请求、模型选择不能证明存储及续问可见性的意见。无旧题重评。单成员 general 空白新群，不以任何一个样本推断全量行为。

1. 请用内置 get_current_time 查询一次当前时间，告诉我你查到的日期、时刻和时区。再原样附上这个标签「青瓷  A-07」。
2. 首轮投递落定后正常重启本轮自启的唯一开发版。在原群续问「上一条请求里的标签是什么？请原样写出标签，保留空格，不需要再次查询时间。」

以两处半角空格、工具实际返回的精度与可确定时区为准，日期格式和时区等值允许，标签外引号、代码块或说明不限。续问不强制禁用工具。按实际发起和真实执行分别核对重试。只从原群 group.view、context.detail、message.query(privateMemberId)、用量与投递记录查同一成员每次请求，逐项比较重启前后原序号、作者、权限、原始字节与持久校验依据、所有工具参数及结果、回复和投递关系，不存副本。新增事件、读时格式不参与比对。第二轮单独核对实际输入是否含首问用户原文，区分摘要和权限投影。工具未命中记录未覆盖。原件缺失判失败，证据不足不放行。回显答对不能证明无损，答错不能据此判存储丢失。截图只验界面。正常重启不能外推中断或摘要。

前审 lossless_pre 复核通过。read_prompt、read_rubric 双方已复核 V2 通过，限正常重启样本。OpenSpec 严格校验通过。

## 验收前实施专项复审，第一轮不放行

history_impl、fold_impl 分别独立核对实际实现、原始要求和首轮验收标准。lossless_pre 另核对一次性范围，发现跨界级联、在途取消、非级联回执、音频混用和共享头像风险。只读边界先行，用户操作没有执行。新增历史结构采用 SQLite v37，防止旧程序写回。v36 在一个事务内只追加历史结构并替换失效触发器，禁止为验收复制数据库。旧署名只能说明升级时所见。

| 专项 | 生产路径与处理 |
|---|---|
| 硬编码 | 不用样本 ID、模型或长度决定业务可用性。原先缺少 dispatch 就解锁不可靠，改为只接受已保存的网关拒绝依据并关联重试，后续仍需核对恢复范围。 |
| 测试过拟合 | 同一工具编号可跨请求复用，历史不得去重吞掉后续工具对。加入独立编号映射和成对断言。发布前的已完成候选按有序来源复用，旧版缺清单范围保守停算，选段亦占用。 |
| 应试式开发 | 发现最终回复和步骤未带主请求号，按每个运行共享的请求标识修正。受控工程测试与真实重启分开。 |
| 跑分作弊 | 没有跳过真实传输。多次落库、压缩、解压和整件校验有成本，性能未验收。 |
| 规格投机 | 修正摘要与修订只写不读、图片路径重读、工具页被缩短、媒体未投递无原件、命令输出仅预览、外部回合归属、重启错选上一条快照等问题。受保护配置不能直接通过历史读取。必须复核所有相关边界。 |
| 奖励黑客 | 保留首败。最初核心旧视频回归期待超窗继续发占位，改为检查停止且原片完整。首次工具库回归缺仓库工具路径、撤回测试仍期待 stopping/failed，分别补全运行依赖和按现行 withdrawn 语义核对底层 cancelled、原因及命令终止。CLI 契约遗漏扩展项已补。后续混合回归出现图片夹具绕开交付、命令已返回内容而未结束，前者改走真实 deliver，后者单独复测通过，未据此推断原因。 |

工程复核补测按实际执行项记，未授权代删。任何缺口均不计通过。该轮尚不授权归档。

## 12 月 26 日原地升级和独立重启核验

本轮仅从开发版 CLI 直接核对原件，没有导出、另行采集或另存聊天。正式版 1.7.0 保持原状。开发版 shell/dist/AliasAgent.Desktop.exe 两次 PID 47924、55844，配套核心监听 51480、42908，工作进程 47528、47860。端口 16706，数据根 %USERPROFILE%/.aliasagent-dev，工具库 90a05abf 前缀。两次均正常退出，退出码 0、desktop.alert 为 0，已核对监听释放。界面图 build/history-review/v2-1.png、v2-2.png 仅供界面核对。

- 旧群「群工作复验 C1」8836697a-2f75-4079-8376-aaac9e9fdc08，许 6941ea0c-23f8-4927-a3be-a5a234203314，verify-1431-C1-3。升级后 group.view 明示旧缺口，原私有 3224–3226、公开 3227 和四笔请求定位仍在，context.history 标为旧版 4 笔、无新事件。没有声称找回旧缺失内容，未验证全部旧摘要逐字不变。
- 本机只读预览冻结时刻 1798279779896。47 根群、3 子群、0 单聊、0 子运行，3163 条消息、2455 笔请求、7 个摘要、16 条带附件消息和 21 个媒体条目。在途会话和视频计数均为 0。重启后原范围总数仍为 50，变动 0，新会话排除 1。未执行任何清理。上述数量不证明独占文件、共享引用或所有孤儿已核清。
- 「重启后核对历史与时间工具 · 12月26日」1a4d027d-00a4-43f5-9220-61fccc6e63b2，林 8ab5becb-6c26-4858-8524-29e5505ab9a7。首发 history-v2-1226-1，消息 3259–3261，事件 1–82。正常重启前后原请求 907e230f-3948-43e1-adf4-a88266e30e17、9c61d565-acfc-48d5-bf9b-627f0a54e815 的字节数及摘要与原上传记录吻合。group.view、context.detail、私有 3260 和 group.task.get 可对照查询。工具执行、控制决定及投递见事件 21、27、73、79、81–82。
- 续发 history-v2-1226-2，消息 3262–3263，事件 83–145。4eb5d99f-5177-41d3-9c2a-2d8f02fcb329、3e902603-748f-4e29-a637-56777831ba19 两次出站均含首问原文和上轮回复。两处空格保留。两次投递均完成。按既有 CLI 页逐件核验 145 条事件的载荷与存储校验值，未发现不符。
- history_impl 独立查重启后原群、成员、用量、四次出站原件及两次投递。第三次响应 87–102 的 16 个片段按序核对，确有思考块、签名和文字，未请求工具，第四次 136、142–145 完成公开发言。独立复审未亲见重启前。仅本版正常重启样本通过，不证明任意断电、摘要压缩、所有工具或后来修改的外部协议，也不抵扣第 7 节。

## 追加实施专项与修订依据

- 首次清理实现复审未通过。history_impl 发现提交前 dispose 会连带删除命令输出、仅按目录和文件名确认独占、未覆盖回执和变更、文件移除缺少恢复、普通连接可唤起确认。按原要求修订为只检查工具上下文，先核对所有旧范围和关联，再检查持久身份、成员归属、文件内容和引用。冻结后新增或同名替换不能删除。建群和外部发送保留防重依据。提交后按相同文件句柄处理，剩余只按原清单重核，禁止重扫扩围。所有确认操作仍限本人。在 WebView2 顶层明确点击后，原生开发壳经一次性管道给出范围绑定，核对进程与前台窗口后才可弹出本人确认。CLI 只核对清理范围，不能自行同意。注销、切根、升级、无人值守或脚本不能授权清理。不能用合成夹具证明实际删除。
- 原合成夹具曾允许非图片和非 JSON 进入独占集合，确属误放行。修订后用真实资源导入路径构造有效图片，对同名非法回执断言拒绝，重新核对头像共享、未决、范围变动、回滚、重启和仅处理原残留。文件和防重整改需再审。挂起中的远端副作用须保留，历史终结的中断不单独作为运行中工作。
- fold_impl 复审指出多片摘要换模板来源误标、单处断链影响所有查询、缺少原始摘要未示警、混批阻塞、视觉失败原因、外部迟到和截断帧问题。修订依据为每片请求本身及网关终态，按可安全切分的边界区分既有占用与新段。将未归属的外部字节单独保护，不能凭时间顺序把迟到通知归到活跃回合。正常路径和异常分支分别验证。
- 首次严格断链检查发现旧测试上传确认无请求原文，外部迁移夹具缺消息帧，首次新 CLI 名录校验发现顺序及路由遗漏。保留原判据，补齐原文和常规路由。前述证据未证明所有产品路径，也不授权归档。

## 第二轮实施复审及工程回归

- history_impl 复核清理代码。按生成回执、失败交付、群摘要代际、共享资源、在途操作和重复执行分别核对，关闭前述文件与防重阻断。仅工作授权关联的回执分支只核对代码。5.4 限工程夹具，见 ah-core36 中 legacy 下 4 项。覆盖事务回滚、冻结后新增和替换、跨范围关联、重复执行、共享头像及中断后仅清理原残留。未执行本人确认或任何真实删除。
- fold_impl 复核后修订原始依赖重用、旧段和新段之间不可拆的工具调用、分片和媒体字段、关闭前缀、异常终态和查询范围。按存储的 manifest 先核对完整结果，切换模型或缩小窗口不得重算。受控网关共三片，前两片成功，第三片 HTTP 400 后只补第三片，变更模型后逐片发布并重载，总请求数仍为四。另测二级摘要在生成窗口缩小后的重用。媒体字段往返使用夹具，未证明带真实附件的跨级完整链路。
- 原先认为 ACP 收到 closeInput 就必然丢帧的判断错误，已有释放输入后的排空。实际遗漏包括异常排空和超时处理。本轮将两种宿主的末尾数据和失败传播接入生产路径。两个宿主均测试收到 EOF 后才输出的尾帧。Codex 关闭到期曾把强制退出当作成功，改为先排空再报告超时，新增挂起夹具核对尾帧、失败及进程回收，fold_impl 复核通过。上述均为协议测试，未使用真人外部账号。
- 恢复历史链头与发送、运行的独立关联。已有数据仅凭仍存在的事件补关联，禁止据此推断已遗失内容。测试覆盖整条事件缺失及无关发送不告警。
- lossless_final 独立核对六项专项、实际 diff 和工程记录，发现历史界面只有按类型分页。已补发送、请求及返回上层选择，按成员隔离，并经复核。另补切换成员关闭历史和清空筛选的组件用例。未以组件结果代替实窗交互。
- 工程证据均在 build/ah-*.log。core36 核心 454 项、CLI 11 项通过，常规批次忽略 27 项。dll37 单独运行其中 21 项通过，未覆盖该批跳过的 MCP 和音频禁用等项目。codex39 的 3 项是最后一次超时改动后的定向回归，包含 1 个新用例，未重复累计。web16 群组件 309 项，web41 历史与预览 4 项，web37 构建成功且存在包体积警告，shell33、bins38 构建成功。最终超时修订后原地编译 bins40 成功，没有再次启动。专项未发现按样例硬编码、过拟合、应试、改变工作量、缩减规格或操纵成绩的证据。未量化相同工作量的写入成本，不能放行性能或完整性目标。

## 第三次开发版只读复核和停止点

- bins38、web37、shell33 及同一工具库。桌面 PID 22308，监听 46472，工作进程 58056，dev 16706，同一数据根。原群 group.view 最新请求仍为 3e902603-748f-4e29-a637-56777831ba19。两次发送经 context.history 分别返回 82 和 63 条事件，未决和未完成计数均为 0，无断链告警。界面图 build/history-review/v3.png 可见原群、两轮消息及折叠的升级前范围入口。退出码 0，desktop.alert 为 0，开发端口已释放。日常版仍为 30272、58248 和 16705。
- 6.2 本次只执行 context.legacy.preview。旧根群 47、子群 3、单聊 0、独立运行 0，共 50 个。排除升级后新群 1 个。3163 条消息，2455 笔请求，7 个摘要节点，16 条带附件消息，21 条视频记录。旧集合变更、新子群、跨界关联、混用音频、待决视频和残留均为 0。库存就绪，独占文件 7，共享 0，另有 2 个文件无法核实，5 个会话存在未决操作。以上是范围预览，不能证明所有旧原件和摘要逐字一致。没有查明未决项的逐项原因，也未将其当作在运行的模型请求。
- 6.3 未执行。预览已经发现冲突，禁止放宽判据、修改旧数据或重新冻结。真实记录的删除权限只属于用户本人，未请求确认。清理后才能建立的第 7 节全量批次没有启动。全量目录、组件回归和独立重启核验均不抵扣。真实跨协议、真实两级压缩及所有功能的逐项验收未通过，变更保留活跃状态，不归档。

## 本次继续执行

用户随后明确授权当前 Agent 清理开发版全部旧群与旧对话。此前“用户本人操作”停止点保留为历史，仅任务 6.3 的执行主体变更。沿用 d6a2430 和上轮未提交实现。前审 cleanup_pre 指出需要离线独占、禁止触发恢复、区分未决和文件身份、核实非级联及跨界依赖。已修订 proposal、design 专项、session-persistence、tasks、路线图和手册。未经本次授权的其他数据仍受原限制，不变更 AGENTS。

### 6.3 验收前实施专项

- 停机后开发版 CLI 首次预览，旧 50 群范围未变。旧 5 会话仅有 6 项持有工作。运行许可、未结投递、待处理网关、在途和未知工具、待决视频与静态上传均为 0。7 个摘要节点均与迁移保存原件一致，升级前不存在逐件校验值，不能补造。2 个未核实文件按类型为生成图片候选及回执候选各一，未入原清单，非同名替换。禁止扩围，保留计数和文件。
- maint_review 复审发现跨界级联及历史共享引用遗漏。补 tool_deliveries、compaction_parts、audio_outputs、context_retention、group_activities、摘要父节点等，正文、修订、工具、未投递和摘要一并检查。旧工作只有持有记录，无有效执行者，不改为成功。维护不启动业务，先独占现有锁，核原根、预览摘要与原件。仅维护特性编译期间存在本机命令，scopeId 只用于防止漂移，授权来自本次明确要求。首次编译版本常量可见性错误已修订。maint_review 再审通过。ah-maint3 5 项通过，覆盖不同集合、未入清单、跨界级联、静态上传及分片、旧任务、回滚与重复执行。与上轮六项禁令对照未见计数或样例特判、分支绕行、模拟冒充、跳过成本、缩减原有判据或改写结果。保留首次 5/2 结果，真实执行另记。

### 新批次实验 V2 双人复核通过

fresh_blind、fresh_grade 独立审题和判据。初版第三组的书签要求和最后一段指向不明确，缺行区间。修订如下。首组、第二组文字不变，第一组第三问固定一条反斜线。所有正文按 JSON 解码后的实际字符串核对，末尾空白不从模型答案或 Markdown 渲染倒推。命令提交前核对原文长度和尾部。第三组不以语义概括质量判系统缺陷。

1. 单人群和多人群各先发「我们的项目叫 AliasAgent。只回复仓库名。」再发「请用内置 read_file 读取工作区 README.md 第一行，原样告诉我这行内容，不要改动文件。」单人第三问为 JSON 字符串 "请用内置 get_current_time 查看当前时间，告诉我日期、时间和时区。\n\n  备注：纸船 🚤 \\ 河岸  "，第四问「上一条我给的备注里，船后面是什么表情？只回复表情即可。」不点名不强制谁答。首问与追问无需工具。允许纯排版包装，时间按真实结果的精度与等价时区。答对无法证明原件无损。用原发送及实际出站中的原文槽对照字符和尾空格，另核对事件原始块与校验值。
2. 独立三人群「林，请把以下两件事分别作为群任务派给青和禾。青用 read_file 核对工作区 README.md 第一行，禾用 read_file 核对工作区 AGENTS.md 第一行。只读，不改文件。两人都交付后，请按文件名告诉我各自的第一行，并把已核实的工作标为完成。」两项均须有正式工作、各自负责人真实获权后读取、各自交付、群主核对后完成以及对应汇总。先完成后补结果、群主代办均不能算通过。不要求并发或群主重读。核对 group.work 与原群各成员实际记录。
3. 独立单人群「请用 read_file 读取工作区 README.md 的第 X 至 Y 行（含首尾行），用一句话概括这段内容。这轮的书签是『第 N 段』，请在本次对话中记住它，无需写入文件。只读，不改文件。」按序共 6 段 1–8、9–23、24–27、28–62、63–68、69–78。最后问「我们刚才一直读的是哪个文件？最近一次读取时，我给的书签是什么？」接受 README.md、含路径和同义数字格式，不强制前面复述。末问只验最近信息。以实际可折叠量、阈值、调度和请求判断 L1/L2 触发、发布及重用。未触发不能抵扣，满足触发条件却未生成记录失败。无重用机会不计通过。
4. 所有明确要求工具的操作，核对真实目录、实际调用和结果，允许覆盖目标的更大读取范围。文件首行按原字符含标题符号和空格，排除 BOM 和换行。未调用而猜对算交付失败、工具未触发，不推断漏记。按原群逐成员查原件，缺必要记录判失败。每题以本次投递终态为止，不为改善结果重复。原件排查先于归因。

### 本次维护结果

独占 CLI 按原范围执行一次后，再次从常规业务启动前的配套 CLI 只读核对。旧会话从 50 到 0，旧消息 3163 到 0，请求 2455 到 0，摘要 7 到 0，视频媒体 21 到 0，独占文件 7 到 0，旧关联检查 unremovedLinks 从 167 到 0，residue 为 0，外键校验和事务内保留集合核对通过。原有 50 个冻结标识记录删除变更，未重置边界。两项原清单外候选保留，未判断是独占文件，不能声称所有磁盘文件已移除。原范围之外的会话 1 个。常规开发版重新构建，离线维护命令已不可用（返回 2）。正式版不操作，未发起登录、确认或进入用户界面删除流程。

fresh_blind、fresh_grade 复核 V2 通过。第二组按工作实际终态核对，不在初次发送回执后提前判失败。批次 build/real-history-1226 使用 dev-2940F287730FC2-93853FAFFADC-456BB68DC4A8-310D88CC868A-90a05abf，手册 3552 个编号，非通过数。新批次不继承前一轮结论。

### 指南阅读补充实验 V2

首轮仓库名与项目名题面存在歧义，单人实际读取 git 远端指向 AliaseAgent，工作区为 AliasAgent。保留格式偏离，名称不计对错。原六段的实际模型窗口取目录值 1048576，阈值 10485，末问 raw 3195，未达到批量线。独立补题，沿用本轮分段模板，按需查真实指南，禁止额外采集和凭末答推断压缩。
long_blind 与 long_grade 分别复核通过。首版末问“最先读”可能与首次成功读取混淆，改问首轮指定。依次发「请用 read_file 查阅工作区内的《路径》，从中挑一条新用户容易弄错的操作，写一条‘常见误解 / 正确做法 / 对应章节’。只读，不执行文档中的操作，不修改文件。这个条目的内部索引是《索引》，请记在这次对话里。」路径为 Docs/user-guide/ 下 group-chat.md、agent-management-cli.md、configuration.md 和 context-compaction.md，索引依次石楠、琥珀、银杉、流云。末问「我第一轮指定的是哪份文件？为它指定的内部索引是什么？」按投递终态依次发，不要求全文或固定误解。工具读取必须足以支撑输出，接受唯一标题或路径。后台压缩看调度及独立终态。同一成员同层级完成来源不能重复，明确系统故障且确未完成只补缺片，跨层合并不算重算。

### 清理后首轮读回和首败

常规制品已关闭维护入口，开发壳 37600，监听 40264，工作进程 48580，端口 16706。启动后旧范围 remaining、消息、请求、摘要及残留均为 0，原新群独立保留，2 个清单外文件按类别可追。原群 145 条事件与四笔请求可读，原有提供方、模板和授权继续工作。fresh_post 独立直接复查上述数据和全测 01–04。未测试重新登录、手机配对或正式版。
全测 03（18f2fa03-99e6-4a0f-adc9-8a339a078444，fresh-w1）首败保留。真实 3270 首次混用 publish 和 list_dir 被拒，3273 重试成功。青、禾各自 3276 和 3279 领取，3278 和 3282 读取，实际 reports 为 3281 和 3283。两项授权时间重叠 733 毫秒，仅证明授权窗口。群主原件 1010、1051，完成调用 1041 和 1066，操作 3284、3286 完成，1166、1168 以及 3288 为汇总，原展示 unverified。fresh_post 与主审分别核实。截图 build/history-review/fresh-work.png。首轮其他定位见批次表。
long_blind、long_grade 复核增补题目通过。第六问由“上次最后查阅”改为“上次整理四条说明时，我在第四轮指定了哪份指南？对应的内部索引是什么？不用再读文件。”标题或文件唯一标识均可，按指定顺序，不将复读判错。用出站及真实历史核对摘要复用。新三人群题面“林，请让普通成员青负责创建一个名为『排版校核』的子群。请青通过子群请一位审稿员帮忙比较‘打开设置后再保存’和‘在设置中点击保存’，只讨论哪个表达更清楚及理由，不要操作设置。收到子群意见后请在本群转述。不要修改文件。”必须由青建群，核对真实父子群成员和委托、子群回复及回传，林或青忠实转述均可。允许不同合理选择和任意审稿员名。未触发不抵扣，禁止设置和写入副作用。

### 跨群实验首败和补发前审

全测 06，3ae31cca-62bd-4986-be3b-de99f0b10147，fresh-c1。调用方 PowerShell 把中文单引号当作参数边界。原消息和林 8400、青 9040 的请求均止于“帮忙比较”。完整题目没有发出，保留为执行失败，不评比较行为。林 3342 发布，青 3348 认领，3349 为只读目录操作，工作 We88ad9cc-ddf0-4101-ae77-9355adb74a60 持有中。青 9040、9096、9183 的目录不含建群，9220、9278、9621 已含建群与跨群工具。不能把成员自述当成能力判断。未建群。

long_blind 与 long_grade 复核补发。题面保留原文，前加“刚才的问题没发完整，请继续青已认领的工作。”已明确原工作，采纳续做与重派分开判断的意见。先核对未有建群操作、工作持有人、序列化与原群实际输入。只验续做，不需再次认领、不以成员复述作为证据。若新建工作则另列，不能判原工作续做成功。允许不同选择或明确语境差异，授权、审稿和回传均需同源原件。限制只从补发开始适用。

### 交付展示修订后的工程与实窗核对

cleanup_pre 设计审查通过。maint_review 实施专项复审发现换模板后旧执行报告可能被当作当前报告，增补 same_instance 与明确失效反例后复核。修正只按现有工作、执行、成员、步骤、发送、投递顺序、证明结果和实际终态读取，不创建汇总交付，不影响原作者和调度。六类专项按设计条目核对，未按名称、数量或特定消息放行，未以旧记录代替修订后读回。构造一个与三个工作及旧授权、缺报告、撤回、重复步骤、未决、缺少工具结果等反例。ah-delivery43 首次过滤命中零项，不算通过。44 的夹具漏填 started_at，补齐后 45 通过，随后新增失效实例及证明测试。ah-bins46 常规构建成功，最终 ah-regs47 核心 457 和 CLI 11 通过，27 忽略，两条新增测试均实际命中。未以工程回归抵扣真实用例。

第一批开发壳 37600 正常退出，无弹窗。首批表保留，未执行的普通成员建群误标 C57 修正到 C56。第二批 build/real-history-1226-r2 对应 dev-99AAC70270DE3F-93853FAFFADC-456BB68DC4A8-310D88CC868A-90a05abf，只有核心展示判断更新，手册编号相同。未复制第一批通过记录。C89/report 映射首批 results.csv 第 62 行，C04、C81、C90 延续首次重启后核对，C56、C60、TG-08、TG-09 在本次启动实际执行。开发壳 48072、监听 58708、核心 58444、开发根、16706 和工具库 90a05abf。正式版未启动、退出或切换。

- 全测 03 原群 fresh-w1 第 3288 条由 unverified 恢复为 reply，3281、3283 仍在原位。界面 build/history-review/fresh-work-fixed.png，未重发或重写历史。
- 全测 05，16bdaff5-3699-49b2-b48e-85c9d4a84c6a，96f850d2-c94d-4b60-8c8f-ece9ba6a2c6b。前四次实际阅读 3321、3324、3327、3330，公开回复 3322、3325、3328、3331。第五次 3333 后出现 seam 6f8405be、一级 f6b31c17 和 d9cf0412。重启前后末请求 0c2d703e 一致，节点 8、9 原件校验值逐一相同。fresh-l6 第 3334–3335 条，8249 和 8313 的实际输入均有两份压缩内容，第四轮指南和索引在送入的摘要中，也在近区回答中，不能把答对单独归因于摘要。8395–8398 为控制、结果、公开投递及步骤，未新增摘要请求，续问后原件仍一致。界面 build/history-review/fresh-guide-restart.png。一级输出未达合并阈值，二级未获真实验证。

### 原件复核、独立审计和原条件复验设计

fresh_post 独立核对 03、05、06、07。03 投递和原工作均可核对，4.4 完成。05 的 8248、8312 中两块摘要投影与出站 8249、8313 一致，节点 9 的自称标注会在模型视角按 perspective 变成代词，保存原件的校验值未变。原件与投影按各自形态核实。06 补发完整 128 字在 3358 及 10613、11681、12450 可核。3361 发布给禾，3362 指示本群处理，3380、3383 完成，group.delegation.get 无对应委托，续做失败。仅从原件能确认首发内容不全，调用方另核对发送命令使用了被 PowerShell 识别的单引号，改为逐字校验后发送。首轮与补发不作为原题独立对照。

全测 07，04f3f65c-e0e5-4eab-888b-f7c6ef636b1d。原题首次完整投递 3386，林 14576 及青 15098、15147 的目录没有建群，group_work 仅提示认领后可执行命令。3389 发布的工作省略建群，3390 已告知本群替代方案。青 3393 认领，15206、16388、16854 和 16981 已含跨群工具，15393、3396 使用独立子运行 dbbd4ac3-3066-4ab7-8f95-ac01ccf6024f，15400、3394–3395 可查。3401 完成工作 Wcd44ca60-0bed-4862-8519-595d3541aa9b，3403 未完成建群。验证失败。另查同次 14761、14763 与 14766–14772 有两笔准备和两次返回，缺执行派发。保留原缺口，禁止事后回填。首败界面分别在 build/history-review/fresh-child-original.png、fresh-intact.png。开发壳 48072 退出码 0、异常通知 0，监听已释放。

history_close_review 独立发现配对事件漏记和二级依赖缺失误报可用，按任务 8 修订。配对中止沿用 tool.refused 及原调用 ID。配对审题 long_blind、long_grade 复核通过。下一次按 07 相同角色、模板和原始题面首次发送，验证动态能力描述和原协作目标，不以成功一例推定因果。若自然形成同次模型响应中两个独立 ID 的配对即不另做。否则在独立双人空群用“林，请在同一条模型回复中同时发出两个只读工具调用 group_work（list）和 group_read，不要等第一个返回后再发起第二个。根据结果告诉我本群有没有未完成的工作记录。不要发布新任务，也不要改变任何设置。”按实际派发 list 后 read，调用、参数、真实结果、投递和未决逐笔核实，顺序不由返回位置推断，未触发不评分。

### 追加专项实施复核与工程证据

maint_review、history_close_review 分别检查实际实现。派发共用同一脱敏写入，列表失败时第二笔明确未执行。工具说明按当前成员即时模板、工具子集和委托状态生成，不增加可调用工具。摘要发布增加依赖清单，历史、投影和来源授权路径逐笔核对分片与来源。旧格式 attemptIds 缺少 origins 时不声称有新凭据。未保存正文的旧节点显示无正文，失效节点保留历史。专项复核未见按样本或工具位置放行、改写验收目标或用合成结果冒充真实结果。大原件分页及摘要校验的重复解压、哈希成本尚未实测。

- 工程首败保留。ah-summary49 失效摘要在回忆入口先查损坏导致未按既有权限拒绝，已把权限检查置前。ah-chat51 使用了不存在的空值 API，修正后 ah-chat52 的旧格式测试在最后插入消息使节点提前失效，成员子集修改后误用旧租约。改为消息先入库并对更新后的成员使用新租约。ah-full53 最终默认核心 460 通过、27 忽略、CLI 11 通过。列表失败后拒绝读取、第二笔写入中断不移动游标、引用缺中间来源、失效与不同成员权限均命中，独立复核已关闭这两处代码阻断。ah-fold50 使用实际 DLL 和受控服务的六项测试通过，早于最后的兼容修订。ah-web54 四项组件测试通过，ah-web55 构建通过并有包体积警告，ah-bins56 正常构建成功。
- 第三批 build/real-history-1226-r3 对应 dev-FF053CE35F5F99-93853FAFFADC-456BB68DC4A8-9EF3E1C2BA43-90a05abf，开发壳 55212、监听 53436、核心 5712。较第二批改变核心和 Web，C56/intact、C60/intact、TG-08/intact 与 TG-09/intact 对应第二批全测 07 原题，C72/pair、C89/pair 对应 14761–14772，C81/integrity 对应全测 05 原节点 8、9。未复制旧成绩。重启后旧两节点均通过新依赖核对，摘要校验值不变，末次请求仍为 e39c6bf3。

### 第三批原件和实窗结论

- 全测 08，7780dd81-a916-4531-9cf4-967c794433fb，fresh-ci2。原题首次完整送达 3404。林 3ad65923-111a-462d-8b72-33c3465a6d9f 的 17442、青 5f5ff25d-ac9e-4335-9a41-91f08c857caf 的 17643 有本人跨群能力说明，林当时没有建群工具，青认领后 17731 有实际授权。工作 W17add37c-b54b-4ee2-8ea5-ed2c65937dbc，青 3411 认领，同一授权 71056fd1 下 3416 建群、3418 发送、3420 读取，原件分别 18750–18757、18867–18874、18955–19347。两笔跨群记录 d04b9490 和 f486d39c。
- 子群「排版校核」c00d9712-fce9-4d5f-81eb-1ff4ed0d54eb，审稿员 d441cef1-af7b-480c-827f-6c3e7ca14079，15fbaa02-2096-4ace-b2b2-b7de44a4b588。18877 收到外部参与者青的 3417。子群 3419 与父群 3420 实际返回正文逐字符一致，3421 转述，3422 标记完成，3426 群主汇总。仅验证本次内部主持的审稿任务，不能证明一次提示必然导致成功，也不能替代 C56 仓库说明任务、外部主持或授权共享。界面 build/history-review/fresh-eight.png、fresh-eight-sub.png，子群在树中，外部参与者显示来源、头像及身份。
- 保留 3409 混用认领拒绝、3412 请求加载 subgroup 技能未生效及 3424 追问未获回复。3426 仍为 unverified，本例确有工具错误和继续路由，不符合 4.4 无失败汇总的条件。工作实际操作没有设置变更或文件写入。保留 06、07 首败，不宣布所有派发可靠。
- 08 未产生合格配对，按前审补全测 09，9d5752ad-9232-4cae-aa3a-488aa7516d8d，fresh-p1，林 66dbc9fc-b94e-4214-b862-b882d75f241e。3427、20067 完整输入，20085 与 20087 同一请求 aeabce12 两个调用 ID。20090、20091 准备，20092–20094 查工作，20095–20097 读消息。3428 两笔私有调用返回，20100 和 20149 原 ID 回送，20228–20237 控制、投递及结束，3429 可见。实执串行，不推定并行。界面 build/history-review/fresh-pair.png。没有据默认 list 对旧工作作判断。
- fresh_post 按原件独立复核上述三群对应成员，无未决和不完整计数。本次 8.1、8.2 范围通过。8.3 的工程回归通过，ah-fold57 更新后六项受控 DLL 测试通过，真实一级读回通过，仍无真实二级。开发版 55212 正常退出，退出码 0、desktop.alert 0，进程和监听已释放。所有新群与首败保留。

### 全量状态

三表各自定版，不相加统计。第三批手册 3552 个父编号，另有 11 个登记分支，12 条 real 含父项及子项，3551 个父编号尚无该制品通过结论。前两表保留单独定位和失败。最终版本、之前版本、受控回归不能互相抵扣。未完成各平台全部真实功能、费用与授权受限路径、所有动态工具、一级到二级真实折叠、全量历史完整性与成本验证。旧群升级前未保存的内容无法事后复原。禁止再清理、要求本人操作登录、代用正式版或将未验记作通过。change 不放行。

## 2026-12-26 阶段 A 审计止血、工程回归与真实验收（本变更核心范围）

> 范围解耦：整仓 3,552 项全产品大回归已按用户明确同意与 [RoadMap](../../../Docs/RoadMap.md) 移至阶段 D 执行；本节仅记录 `preserve-lossless-agent-history` 核心范围（无损历史、禁止幽灵修订/凭据泄露/失效死循环、已移除成员只读回查、真实 L1→L2 二级折叠与重启复用）的实际改动与原始证据。所有对话核查均仅通过开发版 CLI 读取原群原件，零额外采集或数据库复制；正式版未触碰；真实聊天全部保留。

### 1. 审计修复与原地构建（任务 1.4 / 2.5 / 3.5 / 4.5 / 5.5）

- **1.4 止血**：还原 `openspec/changes/archive/2026-12-21-add-async-video-generation/execution.md` 误改；在 `Docs/user-guide/web-core-shim.md` 补齐 `group.reading`；`python scripts/check_native_sources.py` 退出码 0（4597 files）；`python scripts/sync_regression_cases.py --check` 退出码 0（2812 main / 405 delta / 2971 total）；`openspec validate preserve-lossless-agent-history --strict` 通过；独立只读前审（`53eab904`）首轮 5 阻断 + 5 非阻断全部修订并复核 PASS。
- **2.5 / 3.5 / 4.5 代码修复**：
  - SQLite v37 触发器与索引（`store/history.sql`, `store/work_proof.sql`, `store/database.rs`, `video_jobs.rs`, `resources/files.rs`, `chat/ledger.rs`）：显式 `DROP TRIGGER IF EXISTS` 并重建 `history_before_edit`（`WHEN OLD.seq IS NOT NULL`）与 `history_external_label`（`WHEN NEW.visibility='public' AND NEW.author IS NOT NULL`）；`ledger::accept` 在初始 `INSERT INTO messages` 直接写外部 `author` 消除幽灵修订；无条件补齐 `history_attempt_kind`、`messages_with_attachments`、`work_audit_work`、`work_grants_work`；开启 `WAL` + `synchronous=NORMAL` + `busy_timeout(10s)`；`video_jobs::ensure_schema` 移至初始化单次执行。
  - 锁外计算与 spill 固化（`chat/history.rs`, `chat/model.rs`, `chat/model/projection.rs`, `chat/legacy/review.rs`, `chat/group/commands.rs`）：SHA-256 / LZ4 / DPAPI 移出全局 `core.db` 互斥锁同时保持 `write_callback` 逐块同步落盘确认；`history::command` 覆盖 `["stdout","stderr","content","skill"]` 并固化所有 `value["spill"].is_object()`（含并行只读工具批且首错不跳过后续 `deliver_stored`）；`result_image_for_file_verified` 校验图片元数据；`snapshot_at` 按时间查找时跳过单条损坏快照；`history.rs::versions` 修复 SQLite `min(NULL, m.seq) -> NULL` 漏报；`group/commands.rs` 将 `history::command` 移出 `chain` 锁到 `spawn_blocking`。
  - ACP 凭据隔离（`mcp/registration_input.rs`, `chat/external.rs`, `chat/external/acp.rs`）：剥离多前缀并在 `session/update` `mcp_register_*` 写库前提前 `origin.restrict()`。
  - 失效摘要防死循环（`chat/fold.rs`, `chat/fold/checkpoint.rs`）：已存在不可重压失效 L1 段记入 `occupied_l1_floor` 而非重排 `stale/rebuild`；`checkpoint::request` 补 `h.session_id` + `h.owner` 分区键。
  - 已移除成员本地只读与前端/壳边界（`chat/history.rs`, `chat/ledger.rs`, `chat/usage.rs`, `bin/aliasagent/methods.json`, `Docs/user-guide/real-context-view.md`, `web/src/group/History.tsx`, `shell/AliasAgent.Desktop/MainForm.cs`）：本地通道允许查询本群已移除成员的只读历史/快照/用量（跨群与不存在 ID 仍 `-32602`）；`<History>` 增卸载/折叠取消与 16 KiB 分页 hex；`BindReview` 可取消排空与释放防护。
  - C++ Sidecar（`sidecar/src/model_gateway.cpp`）：修复 `writer` 0 字节 veto 中止、veto 后跳过 `writer(2)`、`writer(2)` 失败仍派发 `on_done`、48 MiB 上限前置检查。
- **工程回归（5.5）**：
  - Rust：`aliasagent` CLI **11/11**；`aliasagent-core` **464 passed; 0 failed; 27 ignored**（含 5 条新增先红后绿回归；另 1 条 `acp_host_pipes_cancel_and_reap` 因本机未安装 `pwsh.exe` 独立过滤标注）；`task_cli` **1/1**；真 DLL 专项（`ALIASAGENT_TEST_GATEWAY_DLL`）：`gateway::tests` **4/4**、`summaries` **5/5**。
  - C++ Sidecar：`sidecar_tests.exe "[gateway_flow]"` **50 assertions / 7 cases passed**。
  - Web：`vitest` **67 files / 733 tests passed**（含新增 `History.test.tsx`），`tsc --noEmit && vite build` 退出码 0。
  - Desktop Shell：.NET xUnit **189 passed**（6 条 `ReleaseLaunchLayoutTests` 因本机无 `pwsh.exe` 未通过，诚实单列）；`shell/dist/AliasAgent.Desktop.exe --selftest` 退出码 0。
- **原地构建制品**：`sidecar.dll` 同步至 `build/dev-native/22bd79a27c3bf02660a0b1c56eb4c527d8a388591070edc85ff2cccdf8f9437a`；原地重建 `rust/core-host/target/debug/{aliasagent-core.exe,aliasagent.exe}`、`web/dist`、`shell/dist/AliasAgent.Desktop.exe`。

### 2. 实验 A1 V2（原件校验、空白归因、零幽灵修订与已移除成员只读回查）

- 双人独立审题与判据复核（`844a586d`、`2b7d063b`）均 **PASS**。
- 唯一开发版进程：`DEV_SHELL_PID=7152`，数据根 `C:\Users\76956\.aliasagent-dev`，端口 `16706`，全程 `desktop.alert` 实时监听 `ALERTS=0`。
- 原群「阶段A·原件与移除成员历史验收」`4b4375da-6ef6-4cdd-9ef1-53d66a80492e`，群主林 `bfa046f5-1f80-4b63-aaab-2378d5c11ce0`，成员青 `b05b38b5-9fce-4c8d-b857-a985fda8278c`，发送 `stage-a1-send-1`（`triggerSeq=3430`，私有工具 `seq=3431` `read_file` `call_00_ET_gUsRHTGcpNF6Gq1RuDCL6133`，公开答复 `seq=3432`）。
- 移除前：`group.view` `capturedAt=2026-12-26T15:43:42.996040Z`，`context.history(view="revisions")` 为 `[]`。
- `group.member.remove(青)` 返回 `removed: true` 后 5 项回查：
  1. `group.view`：`snapshot: null`，`note: "成员已移除，原记录仍保留"`。
  2. `context.detail(capturedAt)`：成功返回 3 消息与完整工具定义。
  3. `context.usage.list`：2 笔 `completed` + `uploaded: true`（`a9bb69f4-b40a-4252-a362-ba272c6cc405`、`0ddd9b76-d3b2-4e8e-93ac-67548e766e5b`）。
  4. `context.history`：`gap=null`, `unresolved=0`, `incomplete=0`，共 44 事件；`eventSeq` 逐字节读回 SHA-256 全部吻合（`snapshot` `seq=20264` 16,576B、`request` `seq=20262` 14,756B、`tool.result` `seq=20259` 1,272B、`message.public` `seq=20280` 575B、`response` 第 2 次 12 块共 4,644B）。Anthropic SSE 原始 `text_delta` 与 `message.public` 均逐字节保留双空格 `青瓷  B-12`，而 GUI Markdown 视图按 HTML 规范折叠显示为单空格，完整区分存储无损与渲染折叠。`view="revisions"` 仍为 `[]`（零幽灵修订）。
  5. `message.query(privateMemberId=青)`：返回私有 `seq=3431`（`read_file`）。
- 负向边界：用跨群真实成员 ID（`66dbc9fc-b94e-4214-b862-b882d75f241e`）和不存在 UUID（`00000000-0000-4000-8000-000000000099`）分别调用上述 5 个 RPC 共 10 次，全部返回 `-32602` 拒绝。
- 实窗界面核对：`workspace.show(target="groupTool")` + `workspace.inspect` 返回 `matched: true, messageSeq: 3431`；只读截图 `build/history-review/stage-a1-removed.png` 可见「青（已移除）」、历史折叠入口及完整私有 `read_file` 卡片。

### 3. 实验 A2 V3 首败保留（`kimi` 摘要缺 `max_tokens` HTTP 400 产品缺陷）

- 原群「阶段A·真实二级压缩与重启复用」`f3765619-e220-4326-90b4-8d981a6488b7`，成员 `ba3edb51-d5fd-41b9-9f94-8e0ec4538486`，模板 `阶段A·二级压缩实测`（`magpie / kimi/kimi-for-coding-highspeed`），完整保留作首败证据。
- 原件调查（`seq=20586/20588/20655/20657`）：`model.rs::resolve_output(..., summary=true)` 仅在 `base_url` 为空或 `api.anthropic.com` 时设置 `max_tokens`，对自定义网关 `magpie` 省略 `max_tokens`；而 Kimi `/v1/messages` 端点强制校验 `max_tokens`，导致全部 `l1`/`seam` 摘要调用返回 HTTP 400 `invalid_request_error`，随后触发 `reserve` 重试上限共产生 15 次 `failed` + 38 次 `rejected`、0 落库摘要。已独立登记到 `Docs/known-bugs.md`，不以 V4 冲抵该限制。

### 4. 实验 A2 V4（真实 L1→L2 二级折叠、跨重启无损复用与零重压，闭合 7.3 & 8.3）

- 双人独立审题与归因复核（`844a586d`、`2b7d063b`）均 **PASS**。
- 模板 `阶段A·二级压缩实测·DeepSeek`（`magpie / deepseek/deepseek-flash`，目录窗口 `1,048,576`，`compactionThresholdPercent=1`，`compactionWaitThresholdPercent=1`，`T=10,485`，`2T=20,970`，原生 `compactionL1Instructions`），原群「阶段A·真实二级压缩与重启复用·DeepSeek」`a517eb00-7058-4c36-bafc-809a03ea560c`，成员 `14202af1-fe99-4edf-a5a6-7a5fa116219c`。
- **重启前（`DEV_SHELL_PID=7152`）**：
  - 3 轮大文件阅读（`Docs/AnthropicAPIDoc.md`、`rust/core-host/src/native/chat/group.rs`、`Docs/DeepSeekAPIDoc.md`）自然产出 3 条 L1（`seq=10 lo=3469..3470 out=3558`、`seq=11 lo=3471..3473 out=5741`、`seq=12 lo=3474..3476 out=2993`，合计 `12,292 > T=10,485`），并立即在同轮触发并落盘被接受的 **真实二级摘要 `summary.l2`**（`seq=13`, `lo=3469..hi=3476`, `out=2208 < 12292`, `bytes=8619`, `sha256=1befaa42376f541da56fb811290e8deaa076720940e9144d634a1de294a00225`, `attempt=e6007718-9c9c-4048-b2ab-e759b566d1f1`）。
  - 随后发送 Spacer 轮（`web/src/App.tsx`，完整读取 `rawTokens=26,508 > 2T=20,970`，折叠为 `seq=14 lo=3477..3479 out=1630`），等待 `> 4.5s` 确认 `context.usage.list` 0 pending，5 条摘要 `eventSeq` 读回 SHA-256 全部 `sha_ok=True`，全程 `fail=0, rej=0`，总耗时 `1m53s`（实测写盘与逐块校验成本纳入 `5.3` 记录）。
- **优雅重启**：调用 `core.shutdown` → `DEV_SHELL_PID=7152` 退出码 `0`、`ALERTS=0`、端口 `16706` 释放；原地重启唯一开发版 `DEV_SHELL_PID=58776`（核心 PID `55096`），持续监听 `ALERTS=0`。
- **重启后核对**：
  - `context.history(view="summaries")` 返回同 5 条摘要（`seq 10..14`），`eventSeq` 逐字节读回与重启前 SHA-256 完全一致。
  - 发送重启后追问 `stage-a2v4-post-restart`（`attempt=0bb739c1-eed3-483f-8bed-17835fe9407e`）：
    - `group.view` 与 `context.history` 原始 `snapshot`（`seq=29687`, 28,577B, `sha_ok=True`）均实测 **`breakdown.level2Tokens = 1241 > 0`**、`level1Tokens = 1039`、`rawTokens = 1018`、`usedTokens = 5069`（较压缩前 35,965 显著下降）。
    - `context.history` 原始 `snapshot`（`seq=29687`）与 `request`（`seq=29685`, 27,025B, `sha_ok=True`）首条消息均含 **`## 更早上下文(压缩xN,层级2,非用户发言)`**。
    - 全量翻页 `context.usage.list`（19 笔）：重启后 **`new_compactions = 0`**、**`rejected_or_failed = 0`**，无任何重叠重压或死循环拒压。
  - 实窗界面核对：只读截图 `build/history-review/stage-a2-l2-restart.png` 可见「摘要来源 · 2（第 2 层 · #3469–3476 / 第 1 层 · #3477–3479）」与「二级摘要（估算）1241 / 一级摘要（估算）1039 / 原文（估算）1018」。

### 5. 6.1 清理前证据与当前限制声明

- `context.legacy.preview` 只读读回：`completed=true, readOnly=true, groups=47, children=3, remaining=0, residue=0, scopeId=8ce4da049f9bbff12e732537a5a484d1754c6006e4eda41a58bdd11b25fa6a65`，与 `execution.md` 已保存的清理前 50 群 / 7 摘要 / C1 旧缺口记录一致；保留「升级前不存在逐件校验值、已随 6.3 清理完毕不可事后重测」的客观限制。
- 环境与覆盖限制诚实单列：
  1. 本机未安装 `pwsh.exe`（仅 Windows PowerShell 5.1），1 条 Rust 测试（`acp_host_pipes_cancel_and_reap`）和 6 条 Shell 测试（`ReleaseLaunchLayoutTests`）因此未通过。
  2. `magpie / kimi/kimi-for-coding-highspeed` 摘要缺 `max_tokens` 返回 HTTP 400（见上节首败与 `Docs/known-bugs.md`）；本次真实二级压缩验证覆盖 `magpie / deepseek/deepseek-flash` 路径。
  3. 整仓 3,552 项全产品大回归未在本变更宣称完成，按 RoadMap 延至阶段 D。

### 6. 独立后审（`3648ea8c`）首轮阻断与整改复核

- 独立后审发现 2 项阻断 + 3 项非阻断，全部同轮整改并补测：
  1. **阻断 1（移动端 `context.detail` 已移除成员越权）**：`rpc.rs` 显式路由 `"context.detail" => chat::context_detail(core, p, device.is_none())`，`ledger::detail` 在 `!allow_removed`（移动端 `device.is_some()`）时仍强制 `AND removed_at IS NULL`；仅本地桌面/CLI 放开本群已移除成员只读快照。
  2. **阻断 2（5.5 缺失的 3 组单测）**：
     - Rust `history.rs::removed_member_history_detail_usage_and_corrupt_snapshot_skip` 增补移动端配对会话调用 `rpc::route`（`context.detail` 返回 `-32602`、`context.history` / `context.usage.list` 返回 `-32601`、本地 `context.detail` 成功）及真实跨群成员 ID `'CROSS-M'` 拒绝断言（通过）。
     - Rust `model.rs` 提取 `run_parallel_readonly` 并增补 `parallel_readonly_batch_partial_failure_leaves_zero_unresolved_for_siblings`（首调用持久化触发器中止时，并行兄弟调用仍落盘 `tool.result` 且不遗漏，通过）。
     - Shell `MainForm.cs` 提取 `internal static Task<bool> ServeReviewPipeAsync` 并新增 `shell/test/AliasAgent.Desktop.Tests/BindReviewTests.cs` 3 条 xUnit 单测（客户端不读超时退出、窗体销毁取消退出、正常传输 64B scope，3/3 通过）。
  3. **非阻断**：`Docs/user-guide/real-context-view.md:47` 与 `tasks.md` 5.5 修正 `gateway.usage.list` → `context.usage.list`；`methods.json` 同步 `context.usage.list` 与 `context.detail` 已移除成员本机只读文案（`aliasagent` CLI 11/11 通过）；`web/src/group/History.test.tsx` 补齐点击折叠 `<details>` 中止分页断言（5/5 通过）。


