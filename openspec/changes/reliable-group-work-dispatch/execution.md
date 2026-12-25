# 执行记录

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
