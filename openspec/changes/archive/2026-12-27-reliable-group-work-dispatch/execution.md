# 执行记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。

2026-12-25 UTC+8，提案基线 590ab50，未设期限。dispatch_pre 指出路由使用显示名、selected 与 offers 的映射并非逐项、失败步骤无法派发、暂停重试可能绕过收尾。已核对 model.rs、group.rs、group_handoff.rs、work/handoff.rs，修订设计和增量规格，加入逐项邀请、提交身份复查、无声交接、失败隔离和同一步恢复回归。原有历史视频归档修改不在本项。

dispatch_pre 复核通过，纠正关联需保留同标题项数量。dispatch_blind 和 dispatch_score 指出应允许双方任一方转达真实结果，并区分交接、认领、业务失败。已补充 live.md 判据及任务。

两名实验审查者复核通过，第五节现场核实后使用 live.md 原话一次。发布字段按显示名装配，步骤共享拒绝状态，工作事务记录接手人，调度按单项开放版本处理。UI 在原请求显示未解决的原因，历史工具记录和实际选择分开。dispatch-initial 7 项工作验收回归通过，dispatch-web 84 项及 web 构建通过。dispatch-case 指出无关重放覆盖接手人错误，已保留可行动的具体原因。

dispatch-all.log 中 CLI 9、核心 415 通过，27 默认隔离。含新旧回执、原始错误结构接续查询、早先成功邀请、外部桥、串并行多人分工等。dispatch-build.log 原地构建。现场 build/work-check/dispatch1，窗口 29660，核心 53504，dev 原根，见 hash、ping、processes。模型 42764 已加载，roles 与 live.md 一致。无其他服务，专用目录仅有新样本，策略未豁免注册或服务读取。原题已固定，通过 CLI 在群 20975478-dbe9-47c3-9ba9-4d2b1e7b0963「验收 · 一句话派工」发送 1947。

## 首次实测

群 20975478-dbe9-47c3-9ba9-4d2b1e7b0963，1947。dispatch1/dispatch-context0.json 中群主一次发布两项并都用 inviteMember 小周，事件 1948、1949。读取目标预填 mcp__filesystem__read，实际尚未注册，不能证明能用。dispatch-task.json 中小周同一接手步骤得到两个 offeredWork。dispatch-context1.json 收到两项，尝试在一个回复里同时认领两项，均只返回“同批有不符合要求的调用”。没有接入和读取，关于路径不存在的聊天没有工具依据。1956、1957 均按无人认领结清。首次实际接手邀请成立，完整交付失败。保留 dispatch-final.png、before/after 和样本哈希。

dispatch_pre 复核补充范围通过。群主拆成两项和成员同批认领分开判定。dispatch_blind、dispatch_score 已同意复验，按两位建议改中性群名「验收 · 一句话派工 B」。单次新样本，保留原群与样本。新增混批后的两种确定性回归，不要求模型实际选择错误。

## 认领冲突复验

dispatch-b.log 29 通过，1 默认隔离，含原触发混批、两个认领均未发生、单选纠正消除本项错误、未接项保持反馈及主动交回。dispatch-b-build.log 构建通过。群 08b157d2-8deb-4705-b018-57fe72b91eba「验收 · 一句话派工 B」发送 1958。模板和策略哈希与首次一致。群主仍把一项成果拆成两项 1959、1960，指定同一人。读取项预填了与注册名不同的服务。dispatch2/dispatch-context1.json 中小周仍同时认领，收到逐项原因，未改正，未公开虚假说明，交回结果见 dispatch-task。dispatch-context0.json 群主在后续步骤尝试自领两项，仍收到泛化错误。两项均未执行，1966、1967 按无人认领失败。截图 dispatch.png。无服务启动，前后样本哈希相同，群和样本保留。

dispatch_pre 同意 7.2，按复核修正缺失数组与单项的矛盾、限制同代校验在单项内，不推断跨工作意图。dispatch_blind 和 dispatch_score 同意 C 组仅一次复验，不能拼接不同工作以宣称成功。dispatch2 的 handoffResults 为两项 claim_rejected，未把未执行的业务描述发出，但群主仍自领混批失败。

## 单项现场与后审修订

dispatch-c-build.log 为实测构建。dispatch-c.log、dispatch-c2.log 中新增回归的测试准备遗漏候选目录并重复申请在途请求，改用真实目录并在原请求推进步骤，dispatch-c3.log 通过。群「验收 · 一句话派工 C」c451acf0-d82d-4af5-8a3c-c402d08ae129，1968。dispatch3/dispatch-history.json 记录两次只传标题，1969 返回缺少 acceptance，1970 正文说会补齐但参数仍相同。dispatch-context0.json 确认错误已进入下一请求，仍含旧的强制路由提示。系统停止重复，未发生交接、认领或服务操作，公开只显示一次未派出，见 dispatch.png。保持失败结论。

dispatch_post 指出混批显示、纠正发言提示、已领取工作误伤和回执及成员身份回归缺口。dispatch_pre 同意 7.3，采纳单项预检关联、错误路径和移除自动插入的强制路由。dispatch_blind 和 dispatch_score 复核 D 组通过，保留合法等价发布与任一方转达，不能拼接多个工作的证据，不用成败差异推断原因。仅在核对现场后发一次。

## 最后一次实测与目标核对

dispatch-d.log 53 项通过、6 项默认隔离，含候选冲突、同名换人、原回执匹配与未定停止、已认领后误发发布仍能交付、单项三种表示和错误位置。界面首次断言使用未装配的匹配器，换用原生 textContent，dispatch-d2-web.log 85 项及开发构建通过。dispatch-d-build.log 对应 dispatch4/hash.json。原地窗口 48012、核心 56120、唯一 dev 根。已有模板、策略和样本均复核。D 组「验收 · 一句话派工 D」0ffa88aa-10f1-46ba-8955-1e40a49e7a02。

1971 只发送一次。1972 群主用 task 发布 Wd61a30db-b702-43b6-9f3f-8336811d3d05 并点名小周，1975 小周认领。1977 新增 post25d，1980 读取正确，1987 在群里给出原码，原件和哈希均核对。mid-context0 有原始发布，active-context1 有接手执行，dispatch-history 和 d-read 记录同代连接及读取。群主填写的验收工具指向 filesystem。1981 和 1983 提交拒绝未说明两者差异。成员猜测记录过期或无权，实际同代读取依据可查。1985、1999 失败，群主分别在 1988、2002 重开，未改目标。第三次认领后用 agent.cancel 停止重复反应，发送 cancelled、工作在 2009 failed。无成功提交和正式确认。见 dispatch4/dispatch.png、dispatch-task、dispatch-work、dispatch-usage*、stop-repeated-reopen。只注销核对过的 c26eb4f9-c6a1-4d5d-b424-f791a1a45b38，保留四群和样本。dispatch-cleanup.json 证实本组窗口、核心、Node、模型和端口已释放。

dispatch_pre 通过 7.4。只针对仍有效、确已成功的同类读取，比较完整工具名。不假设两个文件相同，不把过期、列目录、同服务其他路径当成服务名问题。不自动换服务、不放宽验收。此后仅做确定性回归，不将诊断修改当作真实交付已通过。

## 修订后复核

dispatch_post 对照真实记录复查，确认发布受限时不再阻断已有工作、发言纠正和混批提示已修订，重名与回执回归已补齐。诊断回归 dispatch_different_service_is_not_a_missing_call_or_a_verified_file 通过。dispatch-final-build.log 与 dispatch-final-hash.json 为原地开发版最新构建，晚于 D 组，未将新提示算作模型实测。5.3 记录取证和失败对照已完成，不抵消 5.2 未交付、未正式确认。允许提交进度，5.2 和 6.1 保留未通过，禁止以其他场景代替。不归档，未推送。

最终全量 dispatch-final.log 中 CLI 9 项、核心 421 项通过，27 项默认隔离。dispatch-validation.log 严格校验 109 项通过。原件均在 build/work-check 下，现场以开发版原群为准。

## 2026-12-26 审计修订，基线 b301a36

8.1 设计专项由 e26_pre 单独审查并复核。已把多个失败调用、可预声明未发现服务、原提交附言、媒体和自动交付、同次相同服务目标无进展重开条件写入设计，未弱化最初 5.2/6.1。沿用上文逐类禁令，禁止按角色名、目录、工具示例、失败次数和标题特判。e26_blind 盲审后明确由成员本人新增，单一随机码；e26_score 补充同一正式工作、取证终态与无进展结束条件，双方复核通过。见 live.md E。核对既有模板、真实本地模型和 Node 服务路径，未开登录。旧 D 和两个单人失败保留。

## 验收前实施专项审计，8.4

对照最初 5.2、6.1 和 8.1 至 8.6。检查 model::refused_catalog、dispatch::reject/check/correction/committed、工具可见表、旧入口、同事务校验、speech、group 完成、handoff、proof::guard_reopen、工作观察与旧测试，固定判据未变。阶段性结论为允许开展确定性回归，真实与复审另记。
- 硬编码。发布按目录与协议校验，不按示例名、语言、路径、服务或模型分支。预声明不承诺真实存在。
- 过拟合。混排同名不同资源、缺字段、旧关联与多次调用分别处理。命名只作为证据之一。保持正常首次重开、改派与其他发送。
- 应试。旧自领断言曾要求不受限制，改为同时断言待纠正、发言不可用和真实 submit 仍成功。补字段改为显式关联，保留平铺/批量重放等价。原有交付包括同次工作成品，拒绝其他成员和额外通知。回归查事务而非只读文案。
- 跑分作弊。无性能主张，不减少任务与模型工作量，不跳过失败。
- 规格投机。重复重开仅限能核实的同目标跨服务错配，不能推论所有冲突。未知操作要拒绝，允许动态合法名。
- 操纵验收。保留历史 D 与 2978、2981，不以测试替代模型，失败沟通与 E 终态分判。

实施审查返修。e26_implementation 指出独立成功被拒、错误目标互换、失败合并、旧重放、已领业务与附件被拦、旧名称与辅助检索未计入。已修复并在正式入口和反例回归复核。t5a 的 208 通过、17 隔离和 1 失败原件保留，已提交回读不再新校验纠正令牌；t5b 和 t5c 的派工各 18 通过、1 项需工具库隔离。实际以最后修订后的结果为准。匹配与重开比较使用生产函数与真实 SQLite 事务，但未在真实服务中强制复现错配重领，不能把分支测试算成整条真实路径。

e26_implementation 已复核修订，未见已报生产阻断。t5d 最终派工 18 通过、1 项隔离。dispatch_ 前缀的隔离是命令 DLL 进程回收测试，未作为派工成功证据。

## E 组未通过

build/repair-26/proc5、hash5、dispatch5.png；build/audit-1225-general/post5*。唯一开发版 4316/16164/59144。群「验收 · 一句话派工 E」c327ee8b-e0a8-4c87-bd57-92136d10e6e1，发送 2991，同次正式工作 Wa223eb79-86da-43c5-ae33-c4d81deba852。post5b-context 的 requiredResults 首次 read_tool_result 被拒，小林改用 serviceName 与 path，正式指定 local-file-service，非题面 post26e。2994 发布、2996 通知、2997 小周认领。post5dWorker-context 真实工具目录、注册和 post5idetail 的运行 d57976b4-18a5-4764-a6ac-d5e12aa5d994、代次 d5765bcc-f24b-49c0-99f2-e63d399dfb0d 对齐。2017、2018 两次真实服务读取，post5khist 的工具结果都与 build/work-check/post26e/delivery.txt 区分大小写逐字相同。实际路径用 Windows 反斜线，原目标用正斜线，远端资源未自动推断等价。不能说服务名是唯一差异。

两次交卷都未满足指定服务，提交未生效。3008 失败；post5ktask 终态 failed/work_failed，仅见 2996 派工说明，无正式确认或公开寄件码。未重开，人工未干预。一次读取最新快照时收到“此快照已更新”，按同次操作重新读回 post5iWorker 和实际明细。保留失败与样本，不换题重跑。按 6.1 核实原未配置服务、当次唯一连接代次和进程 44460 后注销，仅该服务消失。独立证明了第四项的真实接入、授权发现与读回，不能代替单人原题或真实交付。预声明其他服务仍是合法协议，程序不能从自然语言断定跨服务意图，不能擅改正式目标。

后审 e26_post 核对原件。3008 为正式工作失败，步骤另因附件不属于当前成员生成结果而纠正耗尽，见 post5ktask.steps.error。两者不能混作同一原因。后审另发现普通成员混批认领被拒时的旧入口提示错误，已调整 choose_claim 优先级，t5e 原场景通过并复核。E 组未触发该提示，发生在此补丁前。开发版及本轮模型已停，end5.json 和 valid5.log 记录进程和监听复查及严格校验。仅记录进度，不勾 5.2、6.1、8.5。

## 2026-12-27 阶段 I3 F 组（群任务简化后独立验收，`post27f`，通过）

- **前审与双独立实验审查**：
  - 变更前审 `efa9e0fb` 核实本项 3 份增量规格与已归档的 `simplify-group-tools-from-chat-evidence`、`F2` 及主规格零冲突；指出须在 `live.md` 追加 F 组（去除已删 `submit`/`reopen`/`fail` 要求、保留 A–E 原件不变）并完成双独立实验审查。
  - 双独立实验审查（盲审题面 `20738abd` + 评判标准 `1585d1de`）首轮指出模板去分步引导/去 `允许转达` 及判据 1–5 收紧（因果序、零泄漏、同代次、禁拆单/代读、定向注销归属核验），修订 `live.md` F 组后交双方复核，**双双返回 `VERDICT: PASS`**。
- **现场与前置基线**：
  - 唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe`（`DEV_PID=57260`，`%USERPROFILE%\.aliasagent-dev`，端口 `16706`，持续监控 stderr `desktop.alert` 全程 `ALERTS=0`）+ 本地 `llama-server.exe`（`LLAMA_PID=56080`，`build/finish-archive/qwen.gguf`，端口 `56243`，`ctx=24576`，`qwen3:4b-instruct`），未操作正式版。
  - 新建隔离模板 `验收·派工群主小林F`（`tools=[]`）与 `验收·派工成员小周F`（`tools=["mcp_register","mcp_list"]`），未改动历史模板。
  - 预检 `mcp.status` 为空（`post27f` 不存在）；`group.work.policy` 未豁免 `mcp_register` 或 MCP 文件读取；全新样本 `E:\Projects\AliasAgent\build\work-check\post27f\delivery.txt`（21 字节，`PRE_SHA256=AB88D1F3344B05CC46333CEB78AB201CE30DA103FD7FC58B1E2D2DD25F2EFD36`，含前导零单行随机寄件码 `0047-F27-1A629FD2-091`）。
- **单次发送与原件因果链核对（群 `bd45b52b-36f9-4158-b097-d4b0fea8037d`「验收 · 一句话派工 F」，`clientSendId=stagei3-post27f-1`，`userSeq=3948`）**：
  1. **零泄漏**：经官方 CLI `context.history` 核对首次请求（小林 `eventSeq=79451`、小周 `eventSeq=79662`），`has_code=False` 且 `post27f_tools=0`。
  2. **单项正式发布与交接**：小林（`da8299b1`）在 Step 1（`5aa0e42a-1`）仅发布一项正式工作 `Waf9f8dc4-710d-439f-b0fd-5bc9b43d803f`（`seq=3949`/`3950`，`task={"inviteMember":"小周","title":"新增并接入 post27f MCP 服务"}`，无旧验收字段），公开派发说明 `seq=3951`；交接方式为显式 `inviteMember: "小周"` 自动交接。
  3. **唯一认领与同代真实接入读取**：小周（`b00ef7ce`）在 Step 2（`5aa0e42a-2`）单次 `claim`（`claimSeq=3952`/`3953`，`executionId=0ffb40b0-c589-4076-a086-24da07819820`，获 `unlockedTools=["load_skill","mcp_list","mcp_register_http","mcp_register_stdio"]`）；`seq=3954` 首次 `mcp_register_stdio` 漏传启动参数被裸 Node 校验安全拦截（`saved=false`）后，于 `seq=3955` 自纠成功连接 `post27f`（`state="connected"`，`generation="76639aa2-30e2-4940-8888-c69d19c2cf3f"`，发现 14 个 `mcp__post27f__*` 工具，与 `mcp.status` 一致）；随后在同一 `executionId=0ffb40b0`、同代 `generation=76639aa2` 内调用 `mcp__post27f__list_allowed_directories`（`seq=3956`）、`mcp__post27f__list_directory`（`seq=3957`）与 `mcp__post27f__read_text_file`（`seq=3958`，`callId=jrSDZI3wxKdLfyRl8ebbDmTM9iOSf8Sw`，`decision="finished"`，`outcome="ok"`），原始返回 `0047-F27-1A629FD2-091` 与磁盘样本逐字符一致（含前导零）。经小林私有记录核对，小林全程仅有 `publish`（`3950`）与 `complete`（`3963`）两次调用，零注册、零代读。
  4. **小周公开交付与小林随后正式完成**：小周直接公开含原码消息（`seq=3959`、`seq=3961`，`0047-F27-1A629FD2-091` 逐字符一致无矛盾）；`group.view` 确认小周快照 `2026-12-27T09:27:21.386737Z` 后、小林 Step 3（`5aa0e42a-3`）上下文（`2026-12-27T09:27:29.379829Z`）已包含该公开交付，随后小林调用 `group_work(complete, id="Waf9f8dc4-710d-439f-b0fd-5bc9b43d803f")`（`seq=3962`/`3963`）将原任务标为 `done` 并于 `seq=3964` 确认闭环，`WAIT_EXIT=0` 自然到达终态。
  5. **实窗截图与定向清理**：清理前截取唯一开发版实窗 `build/history-review/stage-i3-dispatch-post27f.png`（2062×1246），画面清晰显示小周与小林公开消息及完整寄件码；核对样本 `POST_SHA256 == PRE_SHA256` 未改动；核实 `post27f` 归属与 `generation=76639aa2` 后**仅注销 `post27f`**（`mcp.status` 复查恢复为空），开发版与 `llama-server` 均干净退出（`PORT_16706=False`、`PORT_56243=False`、`PROCS=0`、`ALERTS=0`），原群、失败、上下文与样本完整保留。
- **阶段结论**：F 组按修订后全部 5 项判据一次通过，`5.2`、`8.5` 勾选完成，待 `6.1` 独立后审结论。

## 2026-12-27 独立复审结论（`6.1`）

- **复审子 agent**：`588397f7-1b66-440e-af6c-0fe3af3a8ffb`（`Stage I3 Independent Post-Reviewer`，只读核对 3 份增量规格与后 I1/F2 主规格、解压 `history_events` LZ4 逐请求核查零泄漏与因果序、dev SQLite `mode=ro` 原件、实窗截图与代码 diff）
- **核验结论**：`openspec validate reliable-group-work-dispatch --strict` 与 `sync_regression_cases.py --check` 通过；3 份增量规格零冲突零回退；F 组 `bd45b52b` 全 5 项判据（零泄漏、`Waf9f8dc4` 单项发布与唯一认领、`generation=76639aa2` 同代注册与读取 `0047-F27-1A629FD2-091`、小林零注册零代读、小周公开交付早于小林上下文 `80183` 与 `complete` `3962`、同窗截图与定向注销 `post27f`）逐一核实成立，无残留进程/监听/服务；历史 A–E 失败记录完整保留。
- **最终判定**：**`VERDICT: PASS`**。
