# 实施记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

基线 18a2cd6。ind_before 前审指出受限连接广播、旧来源工作检查、转让入口、跨群幂等和真实委托证据问题，采纳修订设计第 5 节、请求关联要求和任务 4.1、5.4。ind_prompt 与 ind_rubric 初审指出点名和接单对象易混淆、空群缺历史对照、公开正文和定向事件不同、Friday 的合理理解不唯一。已按以下版本分开。

## 专用根群实验 v2

新建「应用外身份验收 · 根群」只有 general 一名内部群主，使用本轮已核实的 magpie 网关。无其他操作。确认两个有效绑定对该群未授权的实际请求遭拒，先给 Codex 读写，只有它能发言，发「校对记录开始。」作为旧历史对照。随后只给校对助手读取。保存它的游标并断开。Codex 用发言入口发「校对助手，请留意下一次校对。」并通过参与 ID 明确点名校对助手。该句仅作预告，校对助手不接委托。重复原请求一次应只有同一回执。前后对照消息、委托、工作、模型请求增量，核对未启动本群模型，不能靠沉默判断。按可见起点核实标记不可见、预告公开，点名事件无正文，校对助手重连后旧游标两次同 ID，推进无重复，另一身份无此事件。

只撤销本次 Codex 的群参与，再为同一身份明确授予读、发言与委托。新参与 ID 和起点，旧回执不可查。以 Codex 明确委托根群内部群主「请把『请在周五前确认收货』翻译成英文，直接只给译文。无需访问文件。」同键原样重放一次。核对群、作者、请求、目标发送、截止、触发序号、上传的模型输入外部标识及原文、答复和终态事件。重放允许状态演进和同轮工具调用，不能重派。到请求终态或实际截止停止。只有 Codex 能收该结果事件。接受 confirm/acknowledge receipt (of the goods) by/before Friday 等正确表达和问句。错日期、发货、漏收货确认或期限单列内容问题，附解释单列格式问题，不据此推断身份或调度缺陷。未上传、请求失败或混入无关任务均不能算成功。无需文件不作为工具限制。

在校对助手已排空游标、实际等待开始后撤销其本次群授权。必须明确拒绝等待和旧入口，检查无用户回退、原用户历史可见、已撤权方无法再读、Codex 仍有效。保留所有绑定和聊天。核对同一群的 CLI、真实模型及同窗只读截图，不将通知送达解释为外部程序自启动。

ind_before 复核通过，ind_prompt、ind_rubric 复核 v2 通过，固定题面。

## 复审修订和证据

- ind_before 复核头像补充，按原参与 ID 选择头像。可见的归属群使用来源模板和成员种子，独立身份使用登记身份摘要，原文引用按 authorId 解析。失去可见性的归属群回退为参与 ID 图案。ind_after 指出当前窗口未刷新和邀请对象漂移，实窗 b-grant-before 复现，修正登记和授权变更通知、失效选择关闭、私有唤醒保留发言队列。挑战按受限连接一次性使用，确认后清除，断线即失效，不声称按时间失效。
- 本机 UTC+8 2026-12-21。build/cross-ceacc43 下 identity-b-ready、identity-b2-ready，进程 8380 → 49612，同一 dev 根，新旧 19 个群保留。窗口未就绪时 CLI 拒绝 workspace.show，等待真实窗口句柄后成功。b-child.png 是原子群，b-old-detail 为已选 general。根群「应用外身份验收 · 根群」39c4f41a-3c8c-459a-bf13-f14d2d0a55a7，群主 general 263b1825-1089-461c-b031-24b0284db4cb。b-who-a、b-who-b、b-denied-a、b-denied-b 记录授权前无可访问群和两次拒绝。
- b-marker、b-marker-receipt 序号 1142，更新开发版后保留。b-grant-after.png 同窗加入只读校对助手立即从一人变为两人。b-before-b 不见旧文，b-post 与 b-replay 均为同一 1143，b-read-b 仅见 1143。b-mention 与 b-replay-b 都是事件 5，b-next、b-no-echo 无重复及串收。b-before-post 与 b-after-post 无群内模型调用、工作和委托。b-post.png 核对署名和头像。
- b-old-receipt 能查，b-drop-deny-a、b-rejected-replay 拒绝。b-next-who 的新身份 efbae4c2-c9b2-4dde-b246-a3c36edd42f3 从 1143 之后可读。b-delegate、b-replay-delegate 关联同一个请求 704d9a33-bbb7-419b-9cd7-225238fd7935、截止和发送 372044de-9d47-43c9-9557-9cae4274c5c6。b-translated 真实网关请求 28b04305-bf1a-4d01-ae64-4b84c1cfde4c 上传完整外部作者与 1144 原文并完成，1145 为 Please confirm receipt by Friday.。b-translate.png、b-reply、b-outcome、b-result 和 b-result-foreign 核对历史、新旧同一头像和事件 6 仅到原调用者。
- b-wait 已实际等候，在 30 秒截止前撤权，约 508 毫秒后明确拒绝，退出码 4。b-after-deny、b-after-deny-events、b-retained、b-retained-history、b-after-revoke.png 核对撤权、另一人的回执与四条消息原件。只改变本次专用群参与，保留所有本机登记和真实聊天。没有手机、外部进程自动唤醒或新增服务登录验收。
- 回归日志 build/ind-all.log CLI 8、核心 312 通过，23 忽略。build/ind-target3.log 11 项，ind-ui-b2.log 278 项，ind-ui-final.log 76 项（含邀请漂移、原话引用）。这些是不同版本和范围，不累计。旧库迁移及同名重加、撤权、回执重放、失败隔离与并发按对应证据分别判定。
- ind_after 最终独立复核通过，支持归档。build/ind-final.log 14 项通过。核对两类来源、当前群刷新、等待撤权、授权对象失效和私有唤醒队列保留。头像在名单与发言使用真实截图，原话引用使用组件回归。
