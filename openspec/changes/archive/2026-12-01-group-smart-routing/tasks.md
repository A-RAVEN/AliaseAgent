## 1. DB 迁移与群主字段（schema v13→v14）

- [x] 1.1 `lib/services/database_service.dart`：v13→v14 迁移——`sessions` `ADD COLUMN owner_member_id TEXT`（可空、无回填、幂等）；`lib/models/session.dart` 暴露 `ownerMemberId`（可空）；`session_repository.dart` 加 `updateOwnerMember(id, memberId?)`。红先：迁移测试（列存在可空、旧行 NULL、新建组 NULL、二次打开不重复）先看红。【test/unit】
- [x] 1.2 `lib/core/headless_core.dart`：`group.update` 接受 `ownerMemberId`（值必须是该组未移除成员否则 -32602 点名原因；**用原子条件写入** `UPDATE ... WHERE EXISTS(该组未移除成员)` 防与并发移除的 TOCTOU 悬空；显式 null = 取消；缺席 = 不改；链中 busy）；`group.list` 返回 `ownerMemberId`；`group.chain` 新增 additive `routingDecisions` 数组（`{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`，`reason` 可空——降级原因/选空说明；无路由时空数组）。【test/unit】

## 2. 群主路由（`lib/services/group_router.dart` 新建）

- [x] 2.1 路由调用实现：输入装配（触发消息正文 + 成员名单**只含显示名**（模板名/角色名 MUST NOT 进模型请求，与「成员自我身份锚」的 `agentTypeName` 禁入口径一致）+ 最近若干条公开行（实现起点 5 条，live 校准回填））；系统提示 = 群主的生效提示词（模板+覆盖层，复用 `agent_factory` 生效配置解析）+ 路由指令段（「你是本群群主，判断这条消息该由哪些成员回应：只选实质相关成员、宁缺毋滥、输出严格 JSON `{"react": [...]}`、可空数组」）；模型 = 群主生效 provider/model；**用独立 handle（如 `<groupId>::_router`）经 sidecar 网关调用**（不复用群主成员 handle，避免共享 `_chains` 串行闸门与 `cancelRequest` 误伤面）并记录 token 计量。**无状态**：不复用群主成员的会话视图/历史、不写任何消息行、无持久状态。
- [x] 2.2 输出解析与校验：严格 JSON；成员名映射回 memberId（未知名字 = 非法）；`{"react": []}` 合法。红先：解析/校验纯逻辑用例先看红。【test/unit】
- [x] 2.3 纠正重试与可见降级：非法输出按 `kMaxGroupReactRetries`（=2）回投纠正；仍非法 ⇒ 降级全员 + `fallback: true` + 原因；群主模型调用失败 ⇒ 同样降级；降级写核心日志；链永不因路由失败阻塞/failed。红先：降级路径用例先看红。【test/unit】

## 3. 执行器接入与生命周期

- [x] 3.1 `lib/services/group_service.dart`：自发反应触发点在规划前接群主路由（有群主且自发反应开启时）——候选 = 路由选中 ∩ 既有规则；**首个反应轮的 `@mention` 点名成员**（本次发送用户文本点名，作用域与主 spec 一致：mention 强制只作用首个反应轮、`pendingForcedIds` 消费一次即清空）无条件并入排最前，后续反应轮不再因该次点名强制；`speaker`/安静态 mention 定向轮不经过路由；选空无 mention ⇒ `all_passed`；串并行两态生效且**并行规划同样从已收窄候选取子集**（不绕过路由按「空闲即起跑」全员起跑）；无群主走既有路径逐字不动。群主自己也是被路由对象（被选中照常反应/可 PASS/照计预算；**被 @ 点名按 mention 强制口径**，forced_pass/forced_empty 记失败）。
- [x] 3.2 预算豁免与计量：群主路由调用不计 `maxRounds`；被选中成员起跑照常计数；路由 token 计量入 `routingDecisions`。
- [x] 3.3 `routingDecisions` 记录与 `group.chain` 输出；断线重连可恢复。
- [x] 3.4 群主移除级联：清空 `owner_member_id` **下沉到成员软删（`softRemove`）的同一事务内**——覆盖全部软删路径（`removeMember` 正常路径 + `addMember` 失败回滚路径），不留悬空引用；界面可见提示「群主已被移除，编排已关闭」。
- [x] 3.5 `test/integration`：① 指定群主后路由收窄（选 1 人其余零调用零预算）；② mention 覆盖（首个反应轮）与**作用域**（第 2 反应轮起被点名者不再强制、按路由/既有规则）；③ 定向轮零路由调用；④ 选空 all_passed；⑤ 非法重试后降级全员（`reason` 字段有值）；⑥ **预算分模式**（并行：选中 2 人 rounds=2；串行：同批 2 人 rounds=1）；⑦ 群主自己被路由选中照常反应、可 PASS；**群主被 @ 按 mention 强制口径**；⑧ 移除群主级联清空+提示（含 addMember 回滚路径）；⑨ 换群主模板走「先停链」级联、下一条链用新配置；⑩ 无群主走现状（回归：既有群聊用例不改断言全绿）；⑪ 路由输入不含模板名（身份锚守卫：抓路由请求 payload 断言无模板名字符串）。【test/integration】

## 4. Web

- [x] 4.1 成员卡/成员名单加「设为群主」「取消群主」入口（走 `group.update`，链中禁用并给可读原因）；群主卡显示「群主」徽标（可读文本非仅颜色）；组设置区显示当前群主（名字或「未设置」）+ 一句含义（指定即开启路由、每次触发多一次群主模型调用）。
- [x] 4.2 链活动指示显示最近群主路由选择（「群主路由：乙、丙」/「群主路由：全员（降级）」/无群主不显示），断线重连经 `group.chain` 恢复；移除群主后显示「群主已被移除，编排已关闭」提示。
- [x] 4.3 web vitest：设为/取消群主、徽标、组设置区显示、路由显示三态、链中禁用。【web vitest】
- [x] 4.4 web e2e：设群主→徽标→路由显示→取消群主的真实渲染。【web e2e】

## 5. Live 验证（真模型，无头核心）

- [x] 5.1 `integration_test` live：3 人组指定群主，发一条只与单一成员分工相关的消息——断言只有群主选中者起跑（其余零调用）、`routingDecisions` 正确（owner/selected/fallback=false/model/计量）、`@` 点名者必起跑；留截图供 read_image。【integration_test --tags live】
- [x] 5.2 降级与生命周期 live：路由失败降级全员不阻塞；移除群主后级联清空回退全员；无群主组建组行为与现状一致（回归）。【integration_test --tags live】

## 6. 文档同步（同 change，能失败验收）

- [x] 6.1 `Docs/user-guide/group-chat.md`：群主节（是什么/怎么指定取消/行为差异/成本/降级/生命周期/已知限制：路由质量=群主模型、可能漏选 mention 保底、**路由只能看到最近几条公开行**（更早的群上下文不在路由输入里）、v1 不做任务分解、路由是幕后调用不出现在聊天里）。
- [x] 6.2 文档守卫：「设为群主」「群主」徽标、「群主路由：…」等文案与代码 grep 一致（能失败）；`test/unit/group_docs_test.dart` 加锚点。【test/unit】

## 7. 归档预备与全量验证

- [x] 7.1 归档报告任务写明：① 归档顺序必须在 `group-parallel-reactions` 之后（DB 基线 v13、优先级条款依赖）；② 归档时主 spec `agent-group-chat` 的 Purpose 补群主一句（随 parallel 的 Purpose 重写一并）。
  - ① **归档顺序**：本 change 必须在 `group-parallel-reactions` 之后归档——本 change 的 DB 基线是 v13（v13→v14），且「群主与发言路由」的候选收窄条款依赖 `group-parallel-reactions` 的「群聊并行反应模式」① 规划规则（把它收窄成「从已收窄候选取子集」，D8）。**前置已核**：工作树里的 parallel 实现（schema v13 / 并行执行器 / 工作区写锁 / 组设置并行开关）已在位，本 change 未改那些机制。
  - ② **归档时的主 spec 同步**：`openspec/specs/agent-group-chat/spec.md` 的 `## Purpose` 要补一句群主（「群主是普通成员 + 编排职责；指定即开启发言路由」），与 `group-parallel-reactions` 的 Purpose 重写**一并**落地；同时把本 change 的 ADDED「群主与发言路由」「群主管理界面」两条要求并入主 spec，`session-persistence` 加 v13→v14 一段（`owner_member_id`），`user-documentation` 的群主文档要求同步。归档动作本身属另一个步骤（需用户单独发话），不在 apply 内做。
- [x] 7.2 `scripts/sync_sidecar_dll.ps1`（不改 C++，预期 already current）→ `flutter analyze`（改动文件无新增）→ `flutter test -j 1` 全量绿（含既有群聊用例不改断言）。
- [x] 7.3 web vitest + e2e 全量绿；`openspec validate group-smart-routing` 通过。