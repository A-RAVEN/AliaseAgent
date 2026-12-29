# Execution Record — `add-isolated-caller-group-lifecycle`（阶段 L3）

- **状态**：**已完成、独立后审 `4938b1ba` `VERDICT: PASS` 并归档** — 全部代码实现、单测、文档同步、全仓回归门禁、双调用者跨群隔离、纯 CLI 软归档/恢复实窗闭环及 Task `4.1` 真实网关回复补验（原 `HTTP 402` 首败已完整保留，待 `magpie` 恢复且阶段 N `f716ed1` 闭环后在同群完成补验）均已通过，独立后审复核 `VERDICT: PASS` 后执行 `openspec archive`。
- **日期**：`2026-12-29`（首轮实现与首败留存 + 阶段 N `f716ed1` 归档后补验通过）
- **基线提交**：`46d4b33`（立项）→ `45eca02`（阶段 L3 实现）→ `f716ed1`（阶段 N 归档后当前构建补验）
- **环境**：唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（数据根 `%USERPROFILE%\.aliasagent-dev`，端口 `16706`）；日常正式版 `1.8.5` 未触碰且未启动。

---

## 1. AliasAgent 委派核对表（`unattended-long-task` 三道可核门禁）

开发群定位：
- **群名**：`实战·阶段L3 多外部Agent独立建群与软归档隔离`
- **groupId**：`b8f33007-2976-456a-926b-d6d944d8487b`（唯一开发版 `%USERPROFILE%\.aliasagent-dev`，已保留在侧栏）
- **调用者**：`dcac17d0-fa47-4d83-bae8-346b767cbf23`（`Antigravity·F3验收`）
- **成员预设**：`开发群主:general:dev-owner`、`开发编码员:general:dev-coder`、`代码审查员:general:dev-reviewer`（网关 `magpie / deepseek/deepseek-flash`）
- **后台运行**：`AliasAgent.Desktop.exe --profile dev --background`（PID `55772`，运行 1h12m，`DEV_BG_ALERTS=0`，优雅退出 `exit=0`，`PORT_16706=0`）

| 任务项 | 标注归属 | 群 ID | 委托 `requestId` / `clientRequestId` | 实际执行者 | 若主 Agent 补齐/跳过委派的具体原因 |
|---|---|---|---|---|---|
| `1.1` 增量三表与不可变归属触发器 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `52d2e936-3647-4f24-9c9a-deda7015fbd1` (`stage-l3-batch1a-20261229`) | AliasAgent 开发群（`Wc9e2c2b1` / `W92ea8512` / `W81ae84a6` / `Wabf870a8` 全 `done`） | 无跳过 |
| `1.2` `caller.policy.set` 与 `caller.list` 扩展 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `52d2e936-3647-4f24-9c9a-deda7015fbd1` (`stage-l3-batch1a-20261229`) | AliasAgent 开发群 | 无跳过 |
| `1.3` `group.archive`/`restore`、列表归档过滤、写拦截与移动端剥离 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `52d2e936-3647-4f24-9c9a-deda7015fbd1` (`stage-l3-batch1a-20261229`) + 实窗回归补丁（`sessions.rs` 补 `archived`/`restored` 事件标记） | AliasAgent 开发群完成全部核心实现与复审（含 F1 移动端响应递归剥离修复）；主 Agent 在实窗 GUI 验收发现实时同步 Bug 后，于 `sessions.rs` / `independent.rs` 补发 2 行事件标记（因网关此时已 `HTTP 402`） | 仅实窗验出 Bug 后的 3 行实时事件补丁因 `magpie` `HTTP 402` 无法再派工 |
| `1.4` `participant templates`/`create`/`archive` 与 `whoami` 扩展 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `f04e12cc` → `d7b474cf` → `4935f7aa` (`stage-l3-batch1b-*`) | AliasAgent 开发群（`W8fc82f2b` / `W48f8da35` / `W5bed45ed` / `W2361da3e` 全 `done`） | 无跳过（`f04e12cc` 遇瞬时网关工具输入错误后经续派恢复） |
| `2.1` 纯 CLI `participant.rs`、`methods.json`、`public_extensions_v1.json`、`usage.txt` | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `f04e12cc` → `d7b474cf` → `4935f7aa` (`stage-l3-batch1b-*`) | AliasAgent 开发群 | 无跳过 |
| `2.2` Web 协议、归档折叠区、横幅与单测 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `864b609b` → `7e95f738` (`stage-l3-batch2-*`) | AliasAgent 开发群完成 ~98%（`Wb446c1ee` 全部 9 个 Web 文件 + `Wccc2275c` 审查捉出 F1/F2 + `W585224e7` 修完 F1 及部分 F2）；主 Agent 补齐剩余收尾 + 实窗 Bug 根因修复 | `W585224e7` 执行末尾因上游 `magpie` 返回 `HTTP 402` 中断，主 Agent 补完 `GroupView.tsx` 剩余 ~10 行归档禁用、`App.mobile.test.tsx`/`GroupView.test.tsx` 断言，并在实窗验收发现当前群实时归档同步缺陷后于 `App.tsx` + `App.workspace.test.tsx` 根因修复 |
| `2.3` Rust 核心与 CLI 确定性单测 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `d7b474cf` → `4935f7aa` (`stage-l3-batch1b-*`) | AliasAgent 开发群 | 无跳过 |
| `2.4` 4 份用户文档同步 | `[AliasAgent 开发群]` | `b8f33007-2976-456a-926b-d6d944d8487b` | `864b609b` → `7e95f738` (`stage-l3-batch2-*`) | AliasAgent 开发群完成全部 4 份文档更新（`Wb446c1ee`）；主 Agent 补齐 `Wccc2275c` N2 的 3 句微调 | `W585224e7` 遇 `magpie` `HTTP 402` 中断后由主 Agent 补齐 3 句文档微调 |
| `3.1`–`3.2` 全仓测试、保护边界与静态守卫 | `[主 Agent：全仓验证与门禁]` | — | — | 主 Agent | 属于主 Agent 门禁边界 |
| `4.1` 唯一开发版原地构建与实窗验收 | `[主 Agent：唯一开发版原地构建与实窗验收]` | 实测群 `6a2dc51a-43b3-4482-b405-ebd2069ef4f7` | 首败 `stage-l3-accept-b698b269` / `d8737d94`（`HTTP 402`）；补验 `stage-l3-real-gateway-verify-20261229` / `615b3096-bf95-410d-a946-568bd5f32b58`（`completed`） | 主 Agent（首败留存，阶段 N 闭环后同群补验通过） | 属于主 Agent 实窗验收边界 |
| `5.1` 记录、独立后审与归档 | `[主 Agent：收口与独立复审]` | — | — | 主 Agent + 独立后审子 Agent `4938b1ba`（`VERDICT: PASS`） | 属于主 Agent 边界 |

---

## 2. 全仓工程门禁与静态守卫（Task `3.1`–`3.2` — PASSED）

- **Rust 6-crate 全量 `cargo test --manifest-path rust/Cargo.toml --workspace`**：
  - `aliasagent` CLI：`30 passed; 0 failed`（含 `offline_discovery_matches_the_frozen_public_contract`、`route_contract::*`、`participant_actions_cover_templates_create_and_archive_without_connecting`、`mcp_server_subcommand_is_rejected_as_input_error`）
  - `aliasagent-core`：`509 passed; 0 failed; 29 ignored`
  - `task_cli`：`1 passed; 0 failed`
  - `audio-*` / `music-*`：`14 passed; 0 failed`
  - 合计：**554 passed, 0 failed, 29 ignored, 0 compiler warnings**
- **Web `npx tsc --noEmit && npm run build && npm test`**：
  - TypeScript 零错误，`web/dist` 生产构建成功；
  - Vitest：**70 test files, 784 tests passed, 0 failed**（含 `tokens.test.ts`、`protocol.test.ts` 32 methods、`App.mobile.test.tsx`、`App.workspace.test.tsx` 含实时归档/恢复同步回归、`SessionList.test.tsx`、`GroupView.test.tsx`）。
- **静态与保护守卫**：
  - `openspec validate add-isolated-caller-group-lifecycle --strict`：Valid
  - `python scripts/sync_regression_cases.py --check`：Passed（2,960 cases，21 个文件同步一致）
  - `python scripts/check_native_sources.py`：Passed（4,765 project files）
  - 保护目录（`compaction_plan.rs`、`native/mcp/*`、`native/chat/external*`、`sidecar/`、`shell/`、`android/`、`openspec/changes/archive/*`）：零修改；零引入 `mcp-server`。
  - `Docs/user-guide/web-core-shim.md` 已核对包含 `caller.policy.set`、`group.archive`、`group.restore` 三行表格。
- **原地构建的唯一开发版二进制 SHA-256**：
  - `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`：`8753449955D63F4A78C3CA22BB3ED272D0CE10DEC406C1DEECCE8E2871B6143F`
  - `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent.exe`：`AC2833F3A68CCD33F7504A8AD4488D6366519F5B4DA4123CC97FB0B47DBA59E4`

---

## 3. 唯一开发版真实用户路径验收证据（Task `4.1` — PASSED，含首败留存与补验通过）

- **实测实例**：`E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（数据根 `%USERPROFILE%\.aliasagent-dev`，全程实时 stderr 监听 **`DEV_ALERTS=0`**，优雅 `core.shutdown` 后 **`PORT_16706_AFTER=0`**）
- **实测双独立调用者**：
  - Caller A：`dcac17d0-fa47-4d83-bae8-346b767cbf23`（`Antigravity·F3验收`）
  - Caller B：`a23b6cb9-9286-412b-967a-05ddec7373a9`（零策略授权）
- **实测自建群（保留在唯一开发版活跃侧栏，未删除/未隐藏）**：
  - 群名：`阶段L3·多外部Agent隔离与归档实测群`
  - `groupId`：`6a2dc51a-43b3-4482-b405-ebd2069ef4f7`
  - `ownerMemberId`：`abb0c96e-2cc2-4a7b-9e1e-a7a30fff1046`（`开发群主`，模板 `general`）
  - `clientRequestId`：`stage-l3-accept-b698b269`

### 已实测通过项
1. **显式策略授权与窄模板发现**：`caller.policy.set` 为 Caller A 授予 `canCreateGroup=true`、`canArchiveOwnGroup=true`、`maxActiveGroups=2`、`allowedWorkspaces=["E:\\Projects\\AliasAgent"]`、`allowedTemplates=["general"]`；Caller A 执行 `participant templates` 仅返回 `general` + `rolePresets`；Caller B 执行 `participant templates` 被拒（exit 4，统一 `DENIED`）。
2. **越界目录拒绝与隔离自建群**：Caller A 以 `C:\Windows` 调 `participant create` 被拒（`workspace_not_allowed`，exit 4）；以 `E:\Projects\AliasAgent` 调 `participant create` 成功建群 `6a2dc51a-43b3-4482-b405-ebd2069ef4f7`（`createdByCallerId=dcac17d0...`）。
3. **双调用者跨群零可见性隔离**：Caller B 对 `6a2dc51a` 调用 `participant read` / `post` / `delegate` / `archive` 全部返回 exit 4 及完全一致的 `DENIED` 文案，不泄露群存在性。
4. **纯 CLI 软归档、幂等、写拦截、无损只读与恢复**：
   - Caller A 连续两次调用 `participant archive`：首次 `alreadyArchived:false`、二次 `alreadyArchived:true`；
   - 归档后默认 `session.list` 隐藏该群（`IN_ACTIVE=0`）、`archivedCount=1`；继续 `participant post` 被拒（`该群已归档，恢复后方可继续操作`）；显式 `groupId` 的 `participant read`、`group.view`（7,905 B）与 `message.query` 均完整可读；
   - `group.restore` 恢复后 `IN_ACTIVE=1`、`archivedCount=0`，历史记录完整保留。
5. **实窗 GUI 验收与首败根因修复闭环**：
   - **首败发现**：初版实窗截图审查发现，当用户在 GUI 已打开 `6a2dc51a` 时经 CLI 软归档，虽侧栏展开了「已归档（1）」且显示创建来源，但主区缺失 `group-archive-banner` 且发送按钮未禁用。
   - **根因**：`web/src/App.tsx` 在收到 `session.list.changed` 或同群 `workspace.show` 时未原子刷新 `archivedSessions` 并触发 `loadGroup(active, { preserveLoadedContent: true })`，导致 `groupSummary` 保留归档前旧值。
   - **修复与复验**：在 `sessions.rs`/`independent.rs` 为 `session.list.changed` 补充 `archived`/`restored` 事件标记，在 `App.tsx` 原子刷新 `archivedSessions` 并在归档态变化或同群 `workspace.show` 时刷新 `loadGroup`；新增 `App.workspace.test.tsx` 红转绿回归单测；在唯一开发版（PID `58204`，`DEV_ALERTS=0`）原触发条件（先可见打开 `6a2dc51a`，再直接经 CLI 执行 `participant archive` 与 `group.restore`）重新实测并逐像素核对双截屏：
     - 归档态截屏：`build/history-review/stage-l3-archived.png`（155,273 B）— 侧栏自动展开 `已归档（1）` 并高亮该群，主区顶部呈现 `该群已归档（由 Antigravity·F3验收 归档），历史记录完整保留` 横幅与 `恢复到列表` 按钮，下方呈现 `由 Antigravity·F3验收（应用外）创建`，发送按钮及工作区「切换」置灰禁用、「邀请应用外 Agent」隐藏（随后在独立复审后亦已为「设置群公告」与「＋」添加成员按钮补齐 `disabled:opacity-40`）。
     - 恢复态截屏：`build/history-review/stage-l3-restored.png`（152,770 B）— 侧栏「已归档」区自动收起消失（零空闲噪声），群回到主列表顶部，归档横幅消失，发送按钮与右侧写控件恢复可用。

### 独立复审与定点修复记录
- 独立后审子 Agent（`4938b1ba-9504-446a-ba80-47679d135874`）核验核心逻辑、委派门禁 #3（`PASS`）与截屏原件（`PASS`），提出 1 项 `MAJOR` 与 3 项 `MINOR`：
  1. `MAJOR`：`web/src/App.mobile.test.tsx` 误测不存在的 `archived-section-toggle` → 已改为显式断言 `archived-section`、`archived-toggle` 与 `/已归档/` 均为 `null`；
  2. `MINOR`：`rust/core-host/src/native/chat/independent.rs` 在指定 `rolePreset` 时未严格校验 `overrides.toolsSubset` / `overrides.systemPromptAppend` 类型与工具合法性 → 已补全严格校验并在 `independent/tests.rs` 补测 3 类非法输入；
  3. `MINOR`：`web/src/group/GroupView.tsx` 的 `group-announcement-open` 与 `member-add-open` 补齐 `disabled:cursor-not-allowed disabled:opacity-40`；
  4. `MINOR`：修正 `GroupView.tsx` 与 `Participants.tsx` 两处关于核心层拦截范围的注释表述。
- 修复后已重新通过全量 Web `tsc --noEmit && npm run build && npm test`（70 文件 / 784 用例全绿）与全量 Rust `cargo test --workspace`（554 用例全绿，0 警告），并交原独立后审子 Agent 复核。

### 真实网关回复首败留存与补验通过记录（Task `4.1` — PASSED）

- **首败留存（原记录完整保留，不覆盖）**：
  - 原群 `6a2dc51a-43b3-4482-b405-ebd2069ef4f7`、`clientSendId=188d7ec4-eb03-4fcc-8080-51cf8be736a0`、`requestId=d8737d94-a309-4834-83c1-54d33c20af0a`、`triggerSeq=5813`、`memberId=abb0c96e-2cc2-4a7b-9e1e-a7a30fff1046`、`attemptId=b9736789-1d0d-466e-a0a6-e87be09dd32e-1`；
  - 原件报错：`gateway code=-1 stop=: API returned HTTP 402 (HTTP 402, content-type=application/json, end=http_error)`（`status=failed`, `stopReason=member_failed`, `total_tokens=0`），系上游 `magpie` 额度耗尽导致。
- **阶段 N 归档且 `magpie` 恢复后的同群真实网关补验（`2026-12-29` `f716ed1` 构建，PASSED）**：
  - **运行二进制 SHA-256**：
    - `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent-core.exe`：`76F09958D3FAE98FECA217D09139E0846685649095CBC16DBFB8337805A9DE8E`
    - `E:\Projects\AliasAgent\rust\core-host\target\debug\aliasagent.exe`：`3F75A025D54DBB78F227786EB2B9E2CC8088A5A44499B3657C1B44B02339E4F7`
  - **实测实例与收尾**：唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe --profile dev`（PID `42720`，核心 PID `12696`，数据根 `%USERPROFILE%\.aliasagent-dev`，端口 `16706`），全程实时 stderr 监听 **`DEV_ALERTS=0`**，经 `core.shutdown --empty` 优雅退出 **`EXIT=0`**，确认 `PROCS=0`、`PORT_16706_LISTEN=False`，原群保留在开发版活跃列表未删除/未隐藏。
  - **Caller A `whoami` 确认**：`dcac17d0-fa47-4d83-bae8-346b767cbf23`（`Antigravity·F3验收`）返回 `capabilities={"activeOwnedGroups":1,"canArchiveOwnGroup":true,"canCreateGroup":true,"maxActiveGroups":2}`，且 `6a2dc51a-43b3-4482-b405-ebd2069ef4f7` 标注 `createdBySelf=true, delegate=true`。
  - **纯 CLI `participant delegate` 真实网关委托与回执**：
    - `clientRequestId=stage-l3-real-gateway-verify-20261229`、`clientSendId=8d9b1939-26b0-4830-a162-3671508d3bde`、`requestId=615b3096-bf95-410d-a946-568bd5f32b58`、`triggerSeq=5874`；
    - `participant receipt` 返回 `status="completed"`, `delivery={"publicSeqs":[5880,5882],"works":[]}`；
    - Caller A `participant read`（`afterSeq=5873`）读回 `seq=5874`（委托正文）及 `开发群主` 两条公开真实回复 `seq=5880`（`audience="group"`）与 `seq=5882`（`audience="user"`，基于只读核对 `tasks.md` / `execution.md` / `RoadMap.md` 拒绝签发口令且未改动任何文件）。
  - **原群真实上下文与任务原件核对（`group.task.get` + `group.view`）**：
    - `group.task.get`（`clientSendId=8d9b1939-26b0-4830-a162-3671508d3bde`）：`status="completed"`、`stopReason="all_passed"`、`evidenceCompleteness="complete"`、`model="deepseek/deepseek-flash"`（真实 `magpie` 网关）、`requests=7`、`tool_calls=11`（`group_read`/`list_dir`/`grep_file`/`glob_file`/`get_current_time`/`group_send` 全 `done`）、`input_tokens=13646`、`output_tokens=2867`、`total_tokens=16513`；同时验证阶段 N 计量生效：`prefix_changes=0`、`cache_read_input_tokens=57728`、`uncached_input_tokens=13646`、`cache_hit_ratio=0.8088`；
    - `group.view`（`memberId=abb0c96e-2cc2-4a7b-9e1e-a7a30fff1046`）：`attemptId=1e1c4ffc-7318-4cd0-9680-30102f79ae43`（`capturedAt=2026-12-29T11:46:37.818127Z`），`actualInputTokens=15036`、`cacheReadInputTokens=14464`（末轮缓存命中 **96.20%**）、`source="messages.exclusive_proven.v1"`、`prefixChanged=false`。
  - **结论**：Task `4.1` 全部子项（双调用者隔离、越界目录拒绝、纯 CLI 软归档/恢复双实窗闭环与 Caller A `participant delegate` 真实网关回复及真实上下文核对）现已 100% 通过。
