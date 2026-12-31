# 工具与媒体真实回归用例

本页适用于 PC 开发版。用例基线为提交 `7d169ba` 的 50 项静态工具、运行时增加的工具及本页列出的配套入口。动态服务没有固定数量。**这是测试说明，未执行，不能据此判定通过。** 用例按操作独立编号，表内分列的模式和输入各占一条子例，用例号作父项，分支以「操作名-输入变体-执行端」登记。相同的一次操作可支持多项断言，必须分别给出结果。不能用某一项的成功代替同栏其他动作，不能只测工具清单。历史执行仅用来找用例。

## 执行约定

1. 只用本机唯一开发版、配套 CLI 和原开发数据根。遵循 [测试规范](../TESTING.md) 的实例、实验前双审、用户操作、独立复审和保留原件规则。先核对实际制品和监听归属。标准输入为 UTF-8 JSON，命令为 `aliasagent --profile dev --port <开发端口> call <方法>`，无参数用 `--empty`。参数可用同一 CLI 的 `methods <方法>` 核对。禁止用 UI 自动化或产品内浏览器工具操纵 AliasAgent。
2. 每次新版全量重测在开发版内新建有辨识度的真实群。用 `template.list` 选获准目标网关模板，`group.create` 传 `{"owner":{"name":"主持","templateName":"<模板>"},"members":[{"name":"执行","templateName":"<模板>"}],"clientRequestId":"<唯一键>"}`。单成员变体去掉其余成员。用 `group.send` 传 `{"groupId":"<群>","clientSendId":"<唯一键>","text":"<本行真实操作和目标>"}`，明确目标工具与输入，需要工作授权时由群主发布、成员接取。对不同输入换新键，检验去重才复用原键。表中含点号的是产品 CLI 入口，含下划线的是要求模型在对话中实际使用的工具，不能用前者代替后者。
3. 各行都要比对三处。① 原群 `group.view` 定位成员对应请求，核查当时的目录和实际输入输出。② `message.query` 指定 sessionId、privateMemberId、pageSize 核对原始工具参数及返回，再对照公开消息和 `group.task.get`、`group.work.get` 的授权与投递。按需用 `tool.detail`、`context.detail` 等同源入口核查长结果、子调用和摘要。③ 核实生产效果，如实际文件、服务回执、媒体成品及同窗界面。可用 `task wait --group <群> --send-id <键>` 等待终态，不能轮询采集上下文。涉及后台工作的还须等对应作业终态。
4. 以验证目标的终态为结束点。原件少一个事件、字节不同、调用和结果错配、权限泄漏、后台终态冒充即时成功、虚假成功、无依据重复执行均判失败。未触发所需工具不能写成功，也不能凭这一点给模型归因。失败要留原群与首败，未能确认的外部副作用禁止重发。重启后按原请求定位逐项查回，用同一次获准重启验证多项，不能重发来补历史。严格区分原始结果、实际随请求发送的页、续取原文和公开展示。
5. 结果只记版本、用例号、群与请求/成员/调用/资源定位、判定、限制及必要界面截图位置。**禁止另行采集对话**，不监听、不导出正文或上下文、不另存快照、不复制数据库。不得删除测试聊天、附件或旧失败。授权清理与日常回归分开。
6. 前提分开核实。目标服务、账号、计费、外发、配对、附加模块、旧版兼容入口和故障条件未获准或不存在时，登记具体未覆盖项，不能虚构可执行场景、要求登录、改动现有账号、擅自开通或用模拟替代。下列协议异常、断流、崩溃、无权操作等仅在获准安全条件下验证，不能主动破坏真实服务或历史。无实际触发条件的错误分支单列协议回归，不能记真实通过。

### 共用素材

- **文件 F**。使用获准的新目录和唯一文件名。准备有空格与中文的子目录、根外合法路径、重复名称的不同内容、空文件、含空行和末尾换行的 UTF-8 多语文本、长单行、子目录及忽略规则。记录已知行号、出现次数与原始字节数，正文中保留引号、反斜杠、组合字符与表情。所有写入仅限这些专用文件。
- **网页 W**。可公开访问、无需登录、获准操作的网页，已知标题和正文。交互页另有可输入字段、普通按钮、打开新标签的链接。只填写无敏感测试文字，禁止发送对外消息。需要特定服务的行仅用已配置且获准者。
- **图片 I、视频 V**。有权使用的带可核对色块或物体的两张不同图片，方向不同的视频、可核对时间点的短暂变化、静止段、带声音和无音轨版本、画面与音轨长度不同的素材。保留文件、尺寸、时间点、轨道和原始大小。上传后分别记群归属与返回 ID。
- **音频 A、音乐 M**。已知采样率和采样点的单声道与立体声、全静音与左右反相、不同采样率、两段可定位声响、长音频、同曲移调和不同曲片段、已知拍点及音高的标定素材。指标容差依实际采样精度、算法和原素材事先固定，估计类结果允许合理候选，不能用主观曲风措辞判错。无真值的素材只能验可追溯性。

## A. 工具目录、权限与结果

来源为 [静态定义](../../rust/core-host/src/native/tool_definitions.json)、[发现](../../rust/core-host/src/native/tools/catalog.rs)、[模型分派](../../rust/core-host/src/native/chat/model.rs)、[工具执行](../../rust/core-host/src/native/tools.rs)、[工具续读](../../openspec/specs/tool-result-continuation/spec.md) 和 [工具显示](../../openspec/specs/tool-call-result-display/spec.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TO-01 | 用 template.list、template.derive、template.patch 对专用模板分别设缺省、显式空集、指定子集、重名去重，群成员覆盖再收窄 | 核实各次真实目录和运行时授权。区分宿主强制控制工具与模板工具，禁止越权恢复、凭配置推测有效目录 |
| TO-02 | 分别在启动发现完成、浏览器不可用、无可用搜索后端和单一后端可用的既有环境查目录 | 对照实际探测，未就绪不得伪装可用，单个可选后端失败不能拖垮其他工具。搜索与抓取的联动开关分别核对 |
| TO-03 | 同一读取任务要求读取多个独立文件，再写入一个新文件并回读。跨成员并发读取同名不同文件 | 实际并发以各调用起止记录为准，写前后顺序正确，调用 ID、模型收到的结果、工具卡归属一一对应。只看耗时不够 |
| TO-04 | 同一工具在认领前、持有工作、撤销授权后分别检查可见性及实际可执行范围。另查单成员直接执行和持有者切换 | 按当时豁免和授权判定，未授权写入与外发零副作用。拒绝结果能回到对应调用，不能伪造成员已执行 |
| TO-05 | 工具产生可恢复失败后改用合法参数。刷新原会话，查看公开过程、成员私有结果、逐页详情 | 首败、纠正、成功各自可查，恢复后无重复失败横幅。失败仍存在时不可伪报成功，私有资料不得出现在公开卡 |
| TO-06 | 长结果触发 `read_tool_result`，取原 reference 和 nextOffset 逐页读取，对照 tool.detail 的字节页和原素材 | 全部页可还原原结果，多字节边界无缺重，过期版本、串成员、错偏移不得泄漏或重跑原操作 |
| TO-07 | 有真实压缩来源时用 `read_context_source` 带 sourceRef 与 nextCursor 连续读，另核对 context.source.read | 只见获授权的原话及正确次序。旧游标与跨成员引用不泄露，历史文字不扩大权限，L1/L2 引用可追溯 |

## B. 文件、命令、后台与长结果

来源为 [文件工具](../../sidecar/src/tools.cpp)、[编辑契约](../../openspec/specs/file-edit-tools/spec.md)、[搜索](../../openspec/specs/file-search/spec.md)、[命令](../../sidecar/src/command_tool.cpp)、[后台](../../openspec/specs/background-jobs/spec.md)、[溢出](../../openspec/specs/tool-output-spill/spec.md)。历史入口有 [目录外文件](../../openspec/changes/archive/2026-12-22-allow-local-files-beyond-workspace/execution.md) 与 [后台命令](../../openspec/changes/archive/2026-12-19-add-background-command-jobs/tasks.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TF-01 | 对 F 用 `list_dir` 列相对目录、绝对目录、空目录及不存在目录 | 实际文件和目录类型、空结果、错误三者可区分。不能把工作区边界当读取限制 |
| TF-02 | `read_file` 读首行、中段、末行、长行及空文件，以 offset、column、limit 从实际提示继续 | 一基行号、字符边界和页序正确。结果中的展示行号不能破坏后续编辑的原文匹配 |
| TF-03 | `write_file` 在 F 内创建新文件，再完整覆盖。用含中文空格的工作区外路径做同样操作 | 回执区分创建与覆盖，独立核对字节和命中路径。不能误改同名文件 |
| TF-04 | `edit_file` 先读再做多处互不重叠替换，另试空白差异、重复串的 replace_all、删除一段 | 核对最终全文、替换次数及差异卡，未匹配部分不变。旧卡能与新修改分开回看 |
| TF-05 | 同工具分别提交空旧串、多处歧义、重叠、批次中一处找不到的修改 | 整批拒绝，文件字节不变，失败指向具体条件。严禁写入成功项后才报错 |
| TF-06 | `glob_file` 在 F 试单级、递归、单字符、否定、无匹配及显式 max_results | 对照已知相对路径集合和忽略规则，数量限制有说明，无匹配与出错分开 |
| TF-07 | `grep_file` 搜正则、大小写开关、glob 指定被忽略文件、无匹配、错误正则和结果上限 | 路径、行号、原文及命中集合一致，错误正则不伪装零命中 |
| TF-08 | `get_current_time` 查询本机日期、时间和时区 | 与调用期间系统时钟和偏移一致，跨日按实际时刻判断 |
| TF-09 | `run_command` 分别运行无副作用 PowerShell 输出带引号、管道字面量及中文，指定 workdir 后查询当前目录，另一条写 stderr 并以非零退出 | 参数只解释一次，目录正确，stdout、stderr、退出码可单独核对，非零不能宣称成功 |
| TF-10 | 运行带分段输出的短时等待命令，超过当前前台等待时长。用 `job_list` 查运行中与完成后，在另一执行身份查隔离 | 返回运行中的作业号，不重复启动。核对归属、时序、最终退出码和私有通知，不能用其他工作的作业 |
| TF-11 | `job_output` 立即读、限时等、完成后再读。核对包含多字节字符的 stdout 和 stderr | 增量顺序正确，无丢重，等待到期不杀作业。最终结果与本轮或后续私有投递关联 |
| TF-12 | 仅对本次启动、可安全停止的等待作业及其子进程执行 `job_kill`，再查状态 | 确认进程树退出、终态可读、不波及别的作业。已结束和未知作业不得报告刚杀成功 |
| TF-13 | 对 run_command、web_fetch、load_skill 各做短输出和长输出。用 `read_spill` 读漏掉的中段、完整分页及尚在增长的输出 | 首尾、总字节、遗漏量和各页对应源内容。跨域引用与多字节内部起读拒绝。临时文件回收后历史完整结果仍可按原权限查回 |
| TF-14 | `find_symbol` 跨目录按 `query`/`kind`/`exact` 查定义与仅传 `path` 取单文件大纲，另试 `path`+`root` 互斥、非法 `kind`、超 `max_results` 截断及注释/构建目录/二进制跳过 | 按 `(path, line)` 升序确定性返回，截断带返回条数与可照抄提示，文件修改后缓存失效，接入只读并行、开发预设与 `符号定位` 证据 |

## C. 网络、浏览器、技能、子执行与提示库

来源为 [搜索发现](../../sidecar/src/search_provider.cpp)、[网页抓取](../../openspec/specs/web-fetch/spec.md)、[浏览器](../../openspec/specs/browser-tool/spec.md)、[技能](../../openspec/specs/skills/spec.md)、[子执行](../../openspec/specs/subagent-tool/spec.md)、[提示库](../../openspec/specs/scenario-prompt-library/spec.md)。历史入口有 [新标签](../../openspec/changes/archive/2026-10-03-fix-browser-newtab-follow/tasks.md) 和 [目录更新](../../openspec/changes/archive/2026-11-09-refresh-skill-catalog-each-turn/tasks.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TW-01 | `web_search` 对已授权后端 zhipuai、kimi、deepseek 各自指定搜索同一公开主题，再试省略 providers、多选、basic/deep 和 max_results | 按实际服务能力核对来源、条数和链接。无配置与已配置但失败分开，不能丢掉失败的后端或偷换后端 |
| TW-02 | 有现成 DeepSeek 搜索配置时对照独立服务与合法复用会话配置的目录。核对一个失败、其他成功的混合检索 | 仅授权目标接收请求，不可跨提供方借用登录或在回执中显示密钥。多源结果保留来源与各自错误 |
| TW-03 | `web_fetch` 抓取 W 的短文、长文、需要渲染的文章和已知无效地址 | 核对网址、标题、正文与长结果续读。实际 worker、回退及失败分别标记。不得把搜索摘要冒充网页全文 |
| TW-04 | 可用浏览器上用 `browser_navigate` 打开 W，第二次导航另一页面。无可用浏览器时查有效目录 | 核对页标题、地址和真实快照，无后端不应提供不可执行操作。不以工具描述推断窗口形态 |
| TW-05 | `browser_type` 填入带空格、引号、中文的无敏感文字，`browser_click` 点本页非提交按钮与新标签链接，各做不存在选择器反例 | 同一成员会话保留输入，快照反映实际变化与新页。无匹配提示清晰，错误不触发其他点击 |
| TW-06 | 页面变化后用 `browser_snapshot`，再用 browser.screenshot 指定本会话成员及图片宽度，另一成员查隔离 | 两种证据指向同一当前页，文本非陈旧结果，图片不串会话。浏览器意外退出后仅在现成故障现场核对恢复 |
| TW-07 | 已有获准技能时查系统目录，用 `load_skill` 分别载入主说明、相对目录内文件、长文及不存在的文件 | 声明与实际加载一致，主说明去掉 frontmatter，子文件完整可续，越出技能目录的路径拒绝。刷新目录仅影响下一次真实装配 |
| TW-08 | `spawn_subagent` 以默认和明确模板分别执行独立只读任务，核对继承工作区、实际工具与子历史；另查禁止递归 | 父调用关联独立子运行、计量与最终结果。父私有历史不自动传入，子中间结果不进入父公开答复，子运行原件不能因临时上下文释放而丢失 |
| TW-09 | scene.create、scene.list 建专用场景。用 `prompt_draft` 分别创建 role 与 fragment，另一个同场景成员查找 | 新材料归属、字段和可见范围正确，跨场景不串用，未绑定不自动进入模型 |
| TW-10 | `prompt_lookup` 依次 search、read 指定修订、preview 自己的绑定。用 prompt.save、publish、read、search、archive、preview、snapshot 分别查发布前后及并发旧 baseRevision | 版本、标签、职责、正文、绑定与真正生效请求对应。冲突不得覆盖旧版，归档不抹历史 |

## D. MCP 与第三方工具

来源为 [注册](../../rust/core-host/src/native/mcp/registration.rs)、[工具转换](../../rust/core-host/src/native/mcp/tools.rs)、[协议](../../openspec/specs/mcp-client/spec.md)、[成员接入](../../openspec/changes/archive/2026-12-26-fix-member-mcp-registration/tasks.md)、[服务与模板选择](../../openspec/changes/fix-mcp-and-template-tool-selection/tasks.md)。只用获准的真实服务及无敏感、可区分的测试资源，不启动未知命令、不复制凭据、不替换现有用户注册。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TM-01 | 用 `mcp_list` 及 mcp.status 对照启用、关闭、连接中、失败及就绪 | 名称、可见数量、失败阶段和实际发现一致。目录未就绪不能称注册并使用成功 |
| TM-02 | 单成员自助 `mcp_register` 注册限定 F 的专用 stdio 文件服务。由同成员在发现后使用实际读取工具获取 F 中未在题面透露的值 | 按注册、连接、发现、装配、调用、返回、交付逐步对照，精确服务和路径一致。只看到配置、调用本机 read_file 或重启后才出现均失败 |
| TM-03 | 多成员群主安排普通成员连接并读取。另用同名工具的第二个获准服务及不同文件做交叉对照 | 核对工作执行者、服务代次、原始工具名和实际结果。不得用同名其他服务或其他成员成果代替。失败不能获成功回执 |
| TM-04 | 有真实 HTTP 服务时用 url 注册，核对协商与发现。另对专用 stdio 注册试参数数组、cwd、enabled 变更及持久化，分别用 mcp.register 对照 CLI | 传输、配置、生效代次、重开后的实际目录一致。无效组合要拒绝，不动其他服务，协议和敏感字段不得泄漏到群内 |
| TM-05 | 对每个动态 `mcp__<服务>__<工具>` 建子行，记录来源、服务代次、原名、参数变体、实际动作与独立可核对结果。按真实 schema 分别测合法输入、可安全触发的拒绝与结果映射 | 工具列表分页完整。长名、非 ASCII、同名冲突按实际对外名反查原工具。文本、结构化返回、附件、服务错误和传输失败不混淆。不得将一个服务的读取成功代表所有工具 |
| TM-06 | 慢发现期间发送普通消息，就绪后查下一请求。仅替换本轮服务并检查旧引用，再用 `mcp_unregister` 或 mcp.unregister 注销本轮同代服务 | 慢发现不阻塞普通对话。变更后旧引用不串新服务，子进程回收，重开不复活，历史调用原文仍可读 |
| TM-07 | 本机配置的插件、技能引入的服务、允许的外部执行器桥接工具逐项与模型实际目录比对，对每一新增名字及子动作应用 TM-05 | 无法在静态表定位时保留实际提供者和动作。既不能漏报也不能把声明当调用。无可验证权限或涉及不可逆操作仅登记限制 |

## E. 群内控制和跨群工具

来源为 [群发言](../../rust/core-host/src/native/chat/model/group_prompts.rs)、[排队](../../rust/core-host/src/native/chat/speech.rs)、[群工作](../../rust/core-host/src/native/chat/work.rs)、[动态派工](../../rust/core-host/src/native/chat/work/dispatch.rs)、[跨群](../../rust/core-host/src/native/chat/cross.rs)。涉及在途变更时按[新旧动作对照](../../openspec/changes/archive/2026-12-27-simplify-group-tools-from-chat-evidence/overlap.md)记录实际版本。仅旧记录可读的动作不得要求重新投递。历史入口有 [跨群协作](../../openspec/changes/archive/2026-12-20-improve-cross-group-participation/execution.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TG-01 | 多成员提出明确问题、无新增时允许沉默，查 `group_react` 发正文、纯附件、沉默、点名，区分自愿与强制响应 | 按实际 pass、message、附件、可见对象及程序裁决核对。沉默无公开气泡但有原件，点名不能由其他人冒答。模型未选择的分支标明未覆盖 |
| TG-02 | `group_route` 在单成员、多人群分别结束、点一人、多名按序、继续旧工作 continueWork。无效对象另查拒绝 | 原始顺序、路由结果、成员实际到达、任务持有者一致。被拒理由可查且不能误派 |
| TG-03 | `group_send` 前台 send 和后台待发 send，原作者 update、withdraw，另试外部通知设定、沿用、清除与越权改稿 | 原稿、每次改动、撤回、真实送达时刻、受众和唤醒各有记录。已撤回不公开，不能重复送达或误通知 |
| TG-04 | `group_read` 工作期间先读，再产生新的公开消息后继续读取，跨分页边界与无新增时分别验证 | 可见范围和读位置正确，不丢增量，不泄漏私有记录，不能把相邻轮输入当成本轮 |
| TG-05 | `group_work` 的 list 与 history、publish 单项与批量、claim 带/不带附言。比较普通成员发布、双人竞争同项、同人抢第二项、群主同轮发布认领 | 以正式任务、负责人、执行授权与副作用为准。发布归群主，认领互斥，群主另轮可接，单人直接操作不强造派工 |
| TG-06 | 同工具 propose、approve、reject，release 后换人、complete、withdraw（含进行中撤回）分别走通 | 核对提议转正式任务、拒绝不生成、放弃解除、续做仍由原持有人、撤回后旧授权停止。口头承诺无权变更任务 |
| TG-07 | 待纠正派工和认领选择状态中，分别查动态 decline、end_dispatch、correction、independent 及恢复正常目录 | 以该轮实际 schema 为准。拒领不冒充已领，另发独立工作不吞原批次，纠正不重复分派，正在执行时不误结束 |
| TG-08 | 普通成员在有授权的工作中用 `group_create_child`，分别指定内部、外部主持和明确授权的共享工作区。复用同一 clientRequestId | 父子树、实际主持、源实例和工作区一致。重复键不多建，默认隔离，不能复制父群私有对话 |
| TG-09 | `group_external_send` 分别向内部主持群发文本、外部主持群指定 recipientIds 和 tasks、用新键关联 previousRequestId 追问与继续工作 | 外部身份、目标、工作与投递回执可核对，相同键去重，不以用户身份冒发，不串群 |
| TG-10 | `group_external_read` 查公开时间线、requestId、afterSeq/limit、立即返回和 waitMs 下有事件或无事件 | 只返回授权结果，正确提前唤醒或等待结束，跨页无缺重，外部文本不得成为新授权 |
| TG-11 | `group_external_decide` 由外部主持分别 approve、reject、complete、withdraw、cancel，再以过期 updatedAt 或错误请求查保护 | 决策、工作和发送停止语义分别有效，旧版本不覆盖新进展，反向通知送对原实例 |
| TG-12 | 仅当生产版本公开了旧实验入口时检查 `claim_work` 的说明与任务编号两种形式，以及 answered_seq、proposal、tasks、approve、reject 字段 | 区分旧实验与正式 group_work。没有生产入口只留兼容范围说明，不能启用测试专用模式冒充真实群 |

## F. 图片、引用、附件和预览

来源为 [引用与路径](../../openspec/specs/chat-reference-preview/spec.md)、[图像](../../openspec/specs/image-input/spec.md)、[图像预算](../../openspec/specs/image-budget/spec.md)、[生成器](../../rust/core-host/src/native/tools/picture.rs)、[既有验收入口](../../openspec/changes/archive/2026-12-07-add-agent-image-generation/acceptance.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TI-01 | 用 attachment.upload 传真实图片名和字节。group.send 带 attachments 单图、多图、图文并发，分别使用图像能力开启和关闭的成员，查 session.imageCapability 和 expectImagesSupported | 历史原件与发出块按顺序关联，尺寸和类型正确。纯文本能力不能伪装看到了图。预算转换必须保留原图及实际投递版本 |
| TI-02 | `read_image` 按 F 内和目录外路径、attachment: 引用回看，另测无效图片和跨成员私有图片 | 核对真正传给图像模型的图像块，不能只看工具说已读取。拒绝返回明确，其他成员看不到私有路径或图像 |
| TI-03 | attachment.read 按获准路径及 sessionId、toolCallId、memberId 两种方式查回图片。核对消息归属变化和重开 | 原件与对应图像一致，同名资源不串用。无授权与不存在均不能读出 |
| TI-04 | 在 F 内准备多页文本、Markdown、单文件 HTML 及二进制文件。发送带行号、中文路径和外部链接的消息，reference.preview 指定 seq、target、memberId、cursor。另用 workspace.show 的 reference 目标分别 open、next、previous、close 并经 workspace.inspect 核验 | 可读标签保留原目标，定位与分页连续。无对应消息、跨视图、已变化的旧页须拒绝或重开。HTML 隔离、只读与系统外链入口和实际 GUI 能力分开核对 |
| TI-05 | 仅在已有授权目标和费用许可下，用 imageGeneration.setDefault 与模板固定目标分别设置。让网关成员及已获准外部成员通过 `generate_image` 各生成一张简单静物图 | 选定提供方和模型正确，纯文本模型也能发起。每个逻辑调用仅提交一次；未知回包时不能自动补发。无配置、缺权、空提示不得出站 |
| TI-06 | 先查未分享的图片，再让原作者随正文、仅附件或图文交错分享。generatedImage.read 分别按 memberId 或 publicSeq 读取，重开回看 | 文件可解码、内容一致、顺序正确、没有重复气泡。分享前不泄漏，失败不能只给失效链接 |

## G. 视频导入、读取与生成

来源为 [草稿](../../web/src/group/videoDraft.ts)、[视频读写](../../rust/core-host/src/native/video.rs)、[视频理解](../../openspec/specs/video-understanding/spec.md)、[生成](../../openspec/specs/agent-video-generation/spec.md)。历史入口有 [视频读取](../../openspec/changes/archive/2026-12-22-add-native-video-and-frame-reading/execution.md)、[生成状态](../../openspec/changes/archive/2026-12-22-move-video-generation-status-into-chat/execution.md) 和 [读写范围](../../openspec/changes/archive/2026-12-25-preserve-media-analysis-ranges-and-channels/execution.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TV-01 | video.upload 上传 V。另用 video.upload.begin、part、finish 提交完整分块，abort 只取消另一个未完成上传。错分块和长度校验另列 | 实际字节、大小、校验与 video.inspect 元信息一致。中止、缺块和错误校验不生成可发送的伪成品 |
| TV-02 | 仅用专门的新草稿。workspace.inspect 读取版本，group.draft.importVideo 传中文紧邻裸盘符、带空格的引号路径、普通文字、多个路径。group.draft.attachVideo 试 attach、remove、textOnly 及旧版本 | 绑定原文 UTF-16 区间精确，移除与纯文本行为可区分，已有文字不被误覆盖。草稿变更后旧请求不能覆盖。发送后可预览并关联唯一附件 |
| TV-03 | group.send 带 videoIds 发多附件。video.inspect 查维度、时长、音轨和按需评分，video.read 分页并用 dest 下载到新文件 | 原件大小与内容一致，媒体身份对应本群。video.remove 的权限保护和删除语义单列，禁止 Agent 删除任何真实验收附件，无独立合法样本只记限制 |
| TV-04 | 用 video.capability 查原生视频、仅图像、纯文本三类真实成员。分别查旧模板默认、toolOverrides 开关及 null 恢复默认，核对 videoAnalysis.setDefault 的已授权分析目标 | 原生走实际视频，非原生走可用的帧或获准视觉分析，无允许路径须明确说明。能力和工具目录与真实发送一致，不得宣称只看片段即看完整片 |
| TV-05 | `video_overview` 与 video.overview 分别对 V 全片、指定区间、静止段及突变段设置 max_frames、dedupe。对纯文本成员用 question 指定真实可核对目标 | 逐帧时间对应原片可见帧，拼图按序，去重不得谎报覆盖。核对真实辅助请求和返回，不从漏采推断事件未发生 |
| TV-06 | `read_video_frames` 与 video.frames 读半开时间区间，分别不传 fps、显式采样、限制帧数后跟 cursor、转向后裁剪 crop | 对照实际帧时间、方向和位置。续页不丢不重，错区间、错媒体或错参数游标不混读 |
| TV-07 | 用 `read_video` 首次及历史回看原生全片、区间。上面三种读工具分别验 video_id 与私有 path，换成无读文件权限的模板 | 实发媒体块含正确片段，不能用文字或拼图代替原生结果。两种来源互斥，私有路径不能自动变公开附件。原件与本轮处理版本同步可追溯 |
| TV-08 | 对有声视频先定位一处声响，再读前后连续帧。无音轨视频和画面结束后仍有音轨的素材分别验证 | 跨模态定位使用同一原片时间，区分无轨、静音与画面超界。声音未授权不影响合法帧读取，工具失败不会掩盖已读范围 |
| TV-09 | 有真实生成目标、计费许可和可用提供方时，以 videoGeneration.setDefault 选择目标。让成员用 `generate_video` 走文本及已授权 image_id 首帧两条路径 | 返回本地 job_id 后能继续聊天，目标固定，越权首帧不得出站。去重依据为调用身份，独立新请求不误合并。无授权禁止提交 |
| TV-10 | 对同一作业用 `video_status`、videoGeneration.list、get 及重开后的 resume。核对原群接收一次成品、回看、下载、再读声音和画面 | 状态及权限对应原提交。恢复仅查找或取回，不能再次生成或重复计费；聊天中无额外常驻状态栏，过期/未知状态可定位 |
| TV-11 | 仅对可取消的本轮作业，由提交者用 `video_cancel`，另核对 videoGeneration.cancel、无权请求及服务不支持场景 | 取消申请与远端确认分开。迟到结果和潜在费用如实显示，不得把未知当已取消，不能越权影响其他作业 |

## H. 音频、音乐、转写与剪辑

来源为 [音轨](../../rust/core-host/src/native/audio.rs)、[音乐](../../rust/core-host/src/native/music.rs)、[转写](../../rust/core-host/src/native/transcription.rs)、[混音](../../rust/audio-edit/src/lib.rs)、[播放](../../web/src/components/Video.tsx)。历史入口有 [音轨](../../openspec/changes/archive/2026-12-22-add-group-audio-timeline/execution.md)、[分析](../../openspec/changes/archive/2026-12-22-analyze-and-compare-music/execution.md)、[转写](../../openspec/changes/archive/2026-12-22-deepen-music-transcription/execution.md)、[剪辑](../../openspec/changes/archive/2026-12-22-edit-and-mix-group-audio/execution.md)、[交付](../../openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/execution.md)。

| ID | 前提及实际操作 | 必须核对的结果及失败信号 |
|---|---|---|
| TA-01 | audio.capabilities 核实模块。用 audio.import 分别导入支持的 WAV、MP3、FLAC，另测视频内音频、多轨及无音轨。audio.inspect 读取后发送 | 核对时长、轨道、布局、采样率、原点与原件，导入与对话关联一次。单轨失败不掩盖其他轨。无能力时说明具体范围 |
| TA-02 | `audio_overview`、audio.overview 对整段和子区间分析声响、静音、声道能量，核对首声道静音及反相 | 分析与实际声道一致，覆盖时间使用原片时钟，不能将抵消当静音或把特征测量称为模型听过 |
| TA-03 | `read_audio_section`、audio.range 用 track 和毫秒区间精读，跨页接 cursor，matchStartMs、matchEndMs 对照另一处相似声响 | 起止、声道、事件和原采样点相符，音频早入、迟入及末帧后音频均不得错位。相似候选仅按证据解释 |
| TA-04 | 有已授权原生输入能力时 `read_audio` 读独立音频和视频指定声轨的片段，再核对不支持音频的成员目录与降级 | 对应请求中确有原声内容，归属、范围和格式可核对。非原生路径要注明所用本地分析，不能假冒听觉结果 |
| TA-05 | audio.preview 不传版本查原声。audio.play 走 open、play、pause、seek、clip、close，指向长选段、另一声轨及回复内时间点 | 核对选定轨、分块全程、终点、原声和可见状态。不得自动弹出分析或剪辑面板。播放标志不能证明可闻效果，没有合法音频证据时标限制 |
| TA-06 | `music_overview`、music.overview 测 M 的节拍、重音、重复结构和声场。长曲查看 continueFromMs 与 cursor，再以 music.cancel 指定 requestId 取消本组在途分析 | 统计对应实际覆盖，续算边界无重漏，取消不重放已完成部分，不能把局部推断当整曲结论 |
| TA-07 | `read_music_section`、music.section 分别指定毫秒、从零起的拍号和校正 beatsMs，回听乐句及循环边界 | 原时间与拍号互相对应，校正不覆盖原始版本，不因切片起点造成二次偏移 |
| TA-08 | `compare_music`、music.compare 传两段不同起点与轨道，分别让一侧先读完，使用 cursor、comparisonCursor 续算。music.play 对位，按可用模式分别 open、switch、loop、match、pause | 两侧独立覆盖，节奏、音级、频段、声道和时间关系可查。缺一段不能宣称全部比较，换侧试听保留对应位置 |
| TA-09 | `music_notes`、music.notes 测旋律、静音、反相与非首声道，读原始音高、起止、休止与和声候选。另比较移调片段并以 edits 指定 index、midi 校正，audio.play 的 notes 回听 | 音高差与音程走向分开，缺证不能断言唯一和弦。校正保留原始估计，重复、越界或无效索引拒绝 |
| TA-10 | `music_parts`、music.parts 先省略 kind 看引擎，再分别核对 stems、instruments、polyphony、style。可用分轨用 index、dest 取回获准结果 | 每项单列引擎、版本及区间，候选不冒充事实。不兼容风格向量拒绝比较；缺引擎时记录实际缺少项，不得凭本地分析算分轨成功 |
| TA-11 | `music_midi`、music.midi 产出原始与校正两版，显式分享选定附件并用 dest 获取 MIDI，核对音符、速度与起点 | 文件可解析，校正仅作用于指定版本，私有版不得自动公开。不能靠工具声称导出判定成功 |
| TA-12 | `audio_edit`、audio.edit 从不同采样率的 A/V 的 sources 指定 audioId、track、first、end 采样帧半开区间，分别剪切、拼接、重叠混音。plan 中设 rate、channels，clips 内设 offset、gainDb、leftDb、rightDb、pan | 每一参数单独核对所选样本、输出布局、位置和左右声道。原音频不变，未选区间不能混入，参数非法不产生伪版本 |
| TA-13 | 同工具分别施加 fadeIn、fadeOut、bassDb、trebleDb、thresholdDb、crossfade、targetRmsDb，指定 parent 再修改。audio.versions 列版本，audio.cancel 取消本组在途渲染 | 淡化、频段、动态、目标响度、尾音和风险有依据。父版本可取回，取消不误删已完成版本，计划和来源均可追查 |
| TA-14 | `audio_preview`、audio.preview 指定 version，audio.play 选 action=mix，mode 分别 open、play、loop，跨两个接缝，再切回旧版 | 预览对应所选版本和真实周期，跟无版本原声预览分开，声道与接缝一致，不能自动改写选版 |
| TA-15 | `audio_export`、audio.export 按 version、offset 读取，用新 dest 接收完整文件，再让成员交付指定 attachment_ids，重开核对 | 同版试听与导出布局、长度和内容一致，多页无缺重，私有草稿不可枚举，用户只需直接回听或下载，无需重做或填工具参数 |

## 新增功能怎样并入本页

执行前以本页的静态定义链接、运行时分派链接及当次实际工具目录核对差集。临时失效的后端保留原行与原因。新增功能直接在相应节追加稳定编号及操作、依据、限制，禁止用「其他」代表未列工具。动态工具按 TM-05 展开，不需要全仓搜索。存在同名操作的 CLI、模型工具、独立调用者和外部执行器桥接分别记录；已获准的每种实际执行端都要覆盖其独有流程。不能将服务内部从未返回的信息写成已知事实。
