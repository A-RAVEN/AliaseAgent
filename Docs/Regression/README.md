# AliasAgent 全量测试手册

**全测从这里开始，禁止全项目搜索用例。禁止额外采集对话数据。** 只读原群已有真实上下文，截图只验界面。先读 [项目规范](../../AGENTS.md) 和 [测试规范](../TESTING.md)。调用 `$aliasagent-full-test` 可建表、续测和核查漏项。以下均为定义，不代表已测。

## 执行目录

| 表 | 编号 | 内容 |
| --- | --- | --- |
| [核心与协作](core.md) | CORE-C01 起 | 运行环境、配置、CLI、网关、群、派工、外部、压缩、存储和恢复；阶段 O1 新增 CORE-O1-01–03；阶段 O2 新增 CORE-O2-01–04、10–30；阶段 P1 新增 CORE-P1-01–06；阶段 P2 新增 CORE-P2-01–05；阶段 Q2 新增 CORE-Q2-01–04 |
| [工具与媒体](tools.md) | TOOLS-TO-01 等 | 工具、每种动作、动态 MCP、浏览器、搜索、作业、媒体与产物 |
| [界面与平台](ui.md) | UI-L01 等 | 桌面、Web、客户端、管理、移动、部署、恢复和诊断；阶段 O1 新增 UI-O1-01–03；阶段 O2 新增 UI-O2-01–02、08–09；阶段 P1 新增 UI-P1-01–03；阶段 P2 新增 UI-P2-01–02；阶段 Q2 新增 UI-Q2-01–02 |
| [规格场景](specs.md) | S-场景标识.判据版本 | 按能力逐条查操作及判据，含主规格和未归档增量。相同场景合并，变体逐条核对 |
| [历史来源](history.md) | HISTORY-H001 起 | 已知旧用例、真实验收、历史缺陷及被替代版本。每项对应当前用例或列明差异，不把历史研究当产品功能 |

编号由表名与行号标识组合，如 CORE-C01 和 UI-C01 是不同用例。行内并列动作、平台、角色、子命令、输入变体及每个实际动态工具均要独立判定。同一真实操作可覆盖多条断言，分别记录，禁止以一条代替整类。仅在新一轮全量重测中重新执行已测操作，续测只补未测和受修复影响的分支。

升级后需要逐笔核对历史时，按[核心表](core.md)中的 `context.history` 入口查原件。一次性旧会话清理入口已退役，全测期间禁止删除或清理任何真实聊天记录。

## 阶段 O1（五层提示词与卡片/气泡框）新增用例

本次变更（`add-layered-prompts-and-card-assembly`）在操作表新增 6 条稳定编号，并在 `specs.md` 自动生成对应场景条目（运行 `python scripts/sync_regression_cases.py` 同步）：

| 编号 | 表 | 覆盖 |
| --- | --- | --- |
| CORE-O1-01 | [core.md](core.md) | 群共享片段绑定（`dev-group open --group-fragment` / `group.create.update`）、开关 `--no-workspace-instructions`/`loadWorkspaceInstructions` 与各类拒斥 |
| CORE-O1-02 | [core.md](core.md) | `prompt.layers.inspect` 的 L0–L4 来源、草稿 `workspace` 拒绝与配对移动端路径剥离 |
| CORE-O1-03 | [core.md](core.md) | 单轮冻结 `prefixChanged=false` + 跨轮 `prompt_layers_changed` 与 `cacheAnomaly=null`（防假绿） |
| UI-O1-01 | [ui.md](ui.md) | `workspace.show { target: promptLibrary }` 实窗卡片网格与 `workspace.inspect` 命中 |
| UI-O1-02 | [ui.md](ui.md) | 群设置里的共享片段气泡区与工作区规则开关（归档只读禁用） |
| UI-O1-03 | [ui.md](ui.md) | 成员视图默认可见的「已加载规则来源（L0–L4）」气泡区 |

注意事项：`prompt.preview` 与 `prompt.layers.inspect` 的 `promptLayersHash` 不可互比（preview 的 L4 是 `skipped/runtime_not_applied_in_preview`）；`group.view` 的 `promptLayers` 只是摘要（无正文、`path` 仅文件名），核对正文用本机 `prompt.layers.inspect`。

## 阶段 O2（成员重试可见性与运行中跳过）新增用例

阶段 O2 的操作表共 29 条（核心 25 条、界面 4 条），规格场景由 `python scripts/sync_regression_cases.py` 单独同步。

| 编号 | 表 | 覆盖 |
| --- | --- | --- |
| CORE-O2-01 | [core.md](core.md) | `group.step.progress` 控制通道与 `group.chain`/`group.task.get` 的 `runningSteps`（递增 `correctionsUsed`、`gatewayAttempts`、`elapsedMs`、公有白名单脱敏 `lastCorrectionReason`，配对移动端 `canSkip=false`） |
| CORE-O2-02 | [core.md](core.md) | 本机高优 `group.step.skip`：并发跳过 A 不影响 B 完成、尚无汇报且无在途或结果未知审计的独占正式工作退回 `'open'`、`job_stops` 清理、保留瞬间已提交公开原件 |
| CORE-O2-03 | [core.md](core.md) | 跳过边界与拒斥：跳过群主步不丢同请求 `@mention`、唯一步收敛 `stopReason = "user_skipped"`（不误报 `all_passed`）、已暂停步引导 `group.step.end`、已完成步不篡改、重复跳过幂等、归档群/配对移动端拒斥，且不设硬重试上限 |
| CORE-O2-04 | [core.md](core.md) | `dev-group status` 顶层 `report.runningSteps` 与纯 CLI `aliasagent call group.step.skip` 精准跳过单个卡顿成员步（不取消整个委托） |
| CORE-O2-10 | [core.md](core.md) | 公开过程发言在跳过后保留，拒绝无效 submit 动作 |
| CORE-O2-11 | [core.md](core.md) | 双授权撤销的 ABORT 与 ROLLBACK、并发回复确认、三处结算一致与审计保护 |
| CORE-O2-12 | [core.md](core.md) | 取消容量等待时请求计数为零 |
| CORE-O2-13 | [core.md](core.md) | 审计结果未知时工作保持 active |
| CORE-O2-14 | [core.md](core.md) | 最终回复已发布后拒绝跳过，原件不变 |
| CORE-O2-15 | [core.md](core.md) | 先跳过再完成时不发布最终回复 |
| CORE-O2-16 | [core.md](core.md) | 发布确认失败时原件唯一且链报告失败 |
| CORE-O2-17 | [core.md](core.md) | 内置网关实际派发两次与进度计数一致（需显式运行 DLL 测试） |
| CORE-O2-18 | [core.md](core.md) | 外部线程恢复后每次 turn/start 写入计一次 |
| CORE-O2-19 | [core.md](core.md) | 外部请求写入失败不计数 |
| CORE-O2-20 | [core.md](core.md) | ACP 重连不计数，session/prompt 仅计一次 |
| CORE-O2-21 | [core.md](core.md) | 预检和 NUL 转换拒绝，回环零收包、零计数（需显式运行 DLL 测试） |
| CORE-O2-22 | [core.md](core.md) | 暂停及重试前后对比链快照、任务历史及公开字段 |
| CORE-O2-23 | [core.md](core.md) | 新链中精确重放旧跳过请求及越权拒绝 |
| CORE-O2-24 | [core.md](core.md) | 重启时精确隔离、旧记录迁移、正常结束与跳过的恢复差异 |
| CORE-O2-25 | [core.md](core.md) | 重启后待清理拦截归档、已归档工作清单只读 |
| CORE-O2-26 | [core.md](core.md) | 撤销和隔离登记双重失败时的单步终止、跨请求隔离与整链停止条件 |
| CORE-O2-27 | [core.md](core.md) | 未知审计先核销与先恢复、重复调用及后续认领 |
| CORE-O2-28 | [core.md](core.md) | 回复落库后确认及授权撤销同时失败的结算和恢复 |
| CORE-O2-29 | [core.md](core.md) | 停链时全表撤销失败，逐执行停用及回执结算 |
| CORE-O2-30 | [core.md](core.md) | 已取消自动工作的原授权恢复、再认领及归档 |
| UI-O2-01 | [ui.md](ui.md) | 群聊过程行实时进度与本机「跳过该成员」（无工具调用也挂载、非嵌套兄弟按钮防重入、移动端隐藏、空闲/卸载清计时器） |
| UI-O2-02 | [ui.md](ui.md) | 默认聊天视图与 `GroupCorrectionNotice` 的「已由用户跳过」终态（带 `correctionsUsed` 不误报故障）与无 `clientSendId`/跨页活跃步兜底状态条 |
| UI-O2-08 | [ui.md](ui.md) | 延迟回包与混合快照的计数合并、精确跳过、等时重试、终态和切群重连 |
| UI-O2-09 | [ui.md](ui.md) | 跳过失败只在对应尝试提示一次，跨入口可重试，终态清除 |

注意事项：`group.step.skip` 仅本机（配对移动端 `-32601`）；已因自动纠正暂停的步必须用 `group.step.end`；跳过后已提交的公开消息原件保留，删/改原件属于越界。脱敏口径以核心公有白名单为准，界面与文档不得展示私有名单或提示词。

## 阶段 P1（并发群空闲群主与外部工具桥同轮刷新）新增用例

本次变更（`unblock-parallel-owner-and-refresh-external-tools`）在操作表新增 9 条稳定编号（核心 6 条、界面 3 条），规格场景由 `python scripts/sync_regression_cases.py` 单独同步。

| 编号 | 表 | 覆盖 |
| --- | --- | --- |
| CORE-P1-01 | [core.md](core.md) | 并发群成员后台执行时无 `@群主` 新消息立即唤醒空闲群主并直接答复结算 |
| CORE-P1-02 | [core.md](core.md) | 空闲群主并行派发给第三名空闲成员；路由到同在途成员时排队不重入 |
| CORE-P1-03 | [core.md](core.md) | 前序路由仍 `Routing::Waiting`/`Unplanned` 时保 FIFO；`parallelEnabled = false` 串行群保持等待 |
| CORE-P1-04 | [core.md](core.md) | `/mcp/codex` 的 `listChanged`、非敏感 `mcp-session-id`、仅在有效工具名集合变化时推送、15 秒心跳、`Lagged` 合并、满载 503 与槽位回收 |
| CORE-P1-05 | [core.md](core.md) | 四类外部目标的 `recommendedTools` 含基础读写与命令工具，已保存模板不被改动 |
| CORE-P1-06 | [core.md](core.md) | 方案 A：`tools/list` 静态宣告配置允许工具并标注单一待认领前缀，未勾选/撤销/失效绑定/非群主控制工具/`outcome_unknown`（含 `automated`）不泄露；认领前与撤权后硬拒 `execution_permission_required`；`claim` 后不重拉同轮直接执行；`automatic_work` 刷新移除前缀；单聊原绑定轮中撤销模板工具/MCP 断开后直接拒、重拉移除且保留工具可用；群聊原绑定同名同配置重连后旧桥（未认领/已认领）直调由桥端拒、重拉移除 |
| UI-P1-01 | [ui.md](ui.md) | 新建外部模板默认勾选与 `TemplateToolLibrary` 更新后文案、切换目标刷新、已保存模板保留 |
| UI-P1-02 | [ui.md](ui.md) | 并发群空闲群主新回复与在途成员行同屏、刷新后状态一致 |
| UI-P1-03 | [ui.md](ui.md) | 纯 CLI `workspace.show { target: "templateEditor", action: "create", provider, focus }` 打开新建模板表单与 `workspace.inspect` 命中；不可用 provider 不静默回退；脏草稿保护；派生表单隔离；`toolSearch` 展开聚焦；场景素材库未保存内容/进行中操作不被卸载（干净素材库仍可替换）；仅输入未添加的标签后取消或保存成功恢复放行、保存失败保留输入并拦截；建群内嵌新建模板不换页，父/子草稿均保留 |

注意事项：默认群策略下 `read_file`、`list_dir`、`glob_file`、`grep_file`、`get_current_time` 免认领，群策略可收紧，修改文件与执行命令需工作授权；自动响应以开启并行、开启自发反应、前序群主路由完成且群主空闲为前提；SSE 仅在有效工具名集合变化时推送；方案 A 下 `tools/list` 只做配置宣告，执行权一律以服务端实时 `offered()` 硬校验为准（含单聊原绑定、群聊原绑定同名 MCP 重连的 binding+generation 来源核对），单聊不追加待认领标注或群控制工具；`action="create"` 仅用于桌面本机定位（移动端被拒），导航守卫会保护素材库草稿（含未添加的标签输入）与建群/添加成员里的嵌套表单。

本变更新旧场景编号映射（标题变化，两版判据均保留在生成页）：`S-bf1a6dd065a96ce4.a0fbb0365cae2596`（「wave 屏障——群主等代表说完再总结」，主规格）→ `S-ee6d0b90c75001e6.d5f227f519a4f245`（「wave 屏障——同请求内群主等本波代表说完再总结」，本变更 MODIFIED）。旧版保留在 [cases/agent-group-chat.md](cases/agent-group-chat.md)，旧反例不得删除或改写；同需求其余场景标题未变，仅按新正文追加判据版本。

## 阶段 Q2（外部瞬时重试、群主自领续轮与后台作业控制）新增用例

本次变更（`harden-external-retries-owner-self-claim-and-background-jobs`）在操作表新增 6 条稳定编号（核心 4 条、界面 2 条），规格场景由 `python scripts/sync_regression_cases.py` 同步（新增 3 个群聊场景与 1 条 CLI 场景，其余 17 条群主路由场景追加了新判据版本；未发生场景标题变化，因此无旧新编号映射）。

| 编号 | 表 | 覆盖 |
| --- | --- | --- |
| CORE-Q2-01 | [core.md](core.md) | 多人群群主无邀发布后自动安排全新 `stepId` 自领续轮、次轮不循环、同轮 `work_turn_conflict` 不变、`maxRounds` 截停与动态尾部提示口径 |
| CORE-Q2-02 | [core.md](core.md) | 并发双成员群 `backgroundJobs` 实时无正文可见（`dev-group status`/`group.chain`/`group.task.get`）+ 本机 `group.job.kill` 单作业精准终止（`killing`/`alreadyKilling`、`operator_killed`、`terminal` 清除） |
| CORE-Q2-03 | [core.md](core.md) | `group.job.kill` 拒绝边界（视频/取消/终态/未知/`memberId` 不匹配/归档群/配对移动端）、移动端 `canKill = false`（完整与紧凑通知）、外部成员本人 `job-settled` 私有通知隔离与老核心兼容 |
| CORE-Q2-04 | [core.md](core.md) | Codex 投递前瞬时 `-32603` 有界重试与鉴权优先拦截、`Server::open` 失败先 `close()`、`pages()` 合并 `directoryIncomplete`、`turn/start` 后零重试与取消/超时子进程已退出（真实路径需已获准 `signedIn`，否则记受阻；工程路径用 fake app-server 生产调用链单测） |
| UI-Q2-01 | [ui.md](ui.md) | 桌面端折叠与展开过程行都直接展示在途后台作业（成员/类型/已耗时/已静默）、仅桌面端「停止命令」按 `jobId` 防重入、移动端不渲染按钮 |
| UI-Q2-02 | [ui.md](ui.md) | 过程行与兜底状态条跨页共享防重入、同一作业不重复展示、停止失败只提示一次、`backgroundJobs` 为空时文案与既有版本一字不差与 `tokens.test.ts` 零违规 |

注意事项：`backgroundJobs`、`group.job.progress` 与 Web 界面都不得包含命令文本、参数、路径或输出正文；`OperatorKill` 不得覆盖整链 `Cancel`，自然 `done`/`failed` 不得改写为 `killed`/`operator_killed`；本次不得引入 `aliasagent mcp-server`；真实 Codex 路径以 `codex.auth.status` 核对已获准登录态为前提，未获确认时只记受阻与影响，不安排登录或真机任务。

## 执行顺序

1. 固定目标构建、配置作用域、权限、端、已有服务和本次实际可用的场景。只用唯一开发版及配套 CLI。正式版不参与，不假定手机、登录、付费、外发或数据清理授权。没有前提则只记范围和影响，不安排本人操作。正常全测从不删除聊天，本次用户明确授权的旧数据清理仅在 preserve-lossless-agent-history 的 6.3 独立执行，授权不延伸至全测。
2. 运行 `python scripts/sync_regression_cases.py --check`。此检查只访问已约定的主规格、在途规格和生成页。差异用 `python scripts/sync_regression_cases.py` 同步并复核。新增、变更和归档时由负责变更的 Agent 主动执行，不等用户提醒。禁止运行时全仓找测试。只依照手册和本轮 CLI 公开的命令、实际工具目录复核差集。
3. 先看操作表，再按规格目录逐条核对。相同编号的不同判据版本不可同时套用。按本次制品和已实施改动确定适用性，未实现的提案和已替换的旧语义保留来源及判断依据。要求仍在但实现缺失算失败。历史表按明确链接核对既有用例，首败也须复验。实验按项目要求先双人独立审题与判据。
4. 分开执行实现检查、协议与组件回归、真实产品验收。按手册使用真实模型、服务器和工具。先测可读操作，再测相互依赖的写入、后台、重启和恢复。破坏性或未授权路径只记录边界，不自动操作。严禁测试登录、注销、重置用户数据、进入正式版或模拟代答。旧资料含不同年代的操作步骤，不构成本次授权。
5. 逐群逐成员用 `group.view`、`message.query` 的 `privateMemberId` 核查原件，必要时对照 `group.task.get`、`group.work.get`。不监听、不轮询抓取、不导出正文、不复制数据库、不另存快照。按测试规范检查同一真实窗口。保留全部新聊天、失败、重试、附件。只关闭本组启动资源。
6. 独立复审核对有效版本、所有分支、历史对照、首败、真实终态和原件定位。任何应验未验、失败或缺证都不能宣称全量通过。报告未满足的具体要求，不能用总数替代。

## 结果表和续测

技能目录下的 `scripts/plan.py` 只读取本手册。仓库根运行 `python <脚本路径> list` 列计数，`init --build <制品标识> --run build/<新批次>` 建表，`check` 接受相同参数。禁止修改 plan.csv 和 version.json。新批次不继承通过结论。仅存脱敏定位，不写请求、聊天、凭据、思考或附件正文。

- variants.csv 按 parent、variant、scope 分行，分支结果 ID 为 parent/variant。三份操作表每个实际执行的父项必须先登记分支，单一操作可用 main。variant 为不带斜杠的标识，如 TOOLS-TO-01 的 default、empty、named、duplicate 分别登记，不能只填父项。多维组合写成 named-pc-owner。每个分支和父项都须判定，父项汇总全部有效分支。一个分支未解决，父项不得宣称已通过。
- results.csv 按 id、status、evidence、reason 追加每次判定。real 为真实操作，protocol 为仅有协议或组件证据，failed 为真实失败，protocol-failed 为工程回归失败，blocked 为缺条件。covered 指向同批次满足同一断言的实际编号，superseded 只用于确有替代关系的旧判据。两者 evidence 填目标编号，reason 写依据。scope 只标注历史来源核对或尚未适用的规格，填写出处和理由，不计通过。不得用这些状态隐藏仍有效的功能。复验另加一行保留首败和理由。
- 检查程序只核对表内一致性，按编号和层次分别保留首次失败行。真实失败必须用真实复验关闭，工程失败必须有工程复验，不得相互抵扣。它无法证明分支已列全、权限合规、手工依据正确或用例确实吻合真实结果。过期规格和历史来源必须逐项复核，禁止批量跳过。

## 维护

- 新功能即使没有规格，也须在对应操作表追加稳定编号，写明前提、入口、动作、成功终态、失败判据和原件定位方法。更新维护说明及新增专用测试入口。同一功能不能因换名、迁移或改布局丢掉历史反例。
- 主规格和增量中的每条 Scenario 自动生成独立条目。身份取能力、需求名和场景名，内容决定判据版本。正文变化触发复核，标题变化须在本次变更记录旧新映射。归档时同步主规格再同步目录，维护历史直达链接和既有验收差异。旧版在 Git 与原测试结果中保留，禁止直接修改 cases/ 或 specs.md。
- 手册只收录测试定义和已知依据。发现缺漏就在对应页面补齐，禁止等到下一次全测重新盘点全仓。
