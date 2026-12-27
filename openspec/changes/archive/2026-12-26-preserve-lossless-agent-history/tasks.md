## 1. 范围与开工前审查

- [x] 1.1 对照用户原始目标、[设计专项](design.md)、七份增量及现行规格，独立子 Agent 前审，核实修订并记录结论。对齐活跃派工、MCP 和校准变更，不复活旧流程。
- [x] 1.2 以[常设手册](../../../Docs/Regression/README.md)核对本变更核心能力基线、历史首败和真实依赖，逐项标明本次制品适用范围与阶段 D 延后边界；确认当前规格已同步（`python scripts/sync_regression_cases.py --check` 通过），禁止全仓重搜（最终收口前的合并校验见 `7.5`）。
- [x] 1.3 核实开发版身份、授权、CLI、原群 C1 及已有原件可用范围。禁止另行采集、监听、轮询抓取、另存、导出、复制数据库和删除真实聊天。仅 6.3 按后续单次授权执行，其他任务无删除权。无法独立执行的条件只记限制及影响，不安排本人登录或要求设备。
- [x] 1.4 阶段 A 止血与修订前审：还原已归档文件 `openspec/changes/archive/2026-12-21-add-async-video-generation/execution.md` 的工作区误改；在 `Docs/user-guide/web-core-shim.md` 补齐 `group.reading` 文档行，使 `python scripts/check_native_sources.py` 返回退出码 0；完成本次修订后工件与 [RoadMap](../../../Docs/RoadMap.md) 顺序的独立只读前审与复核。

## 2. 生产路径无损保存

- [x] 2.1 扩展现有 SQLite 事件与原件存储、版本、按权限去重和完整性校验。先验证迁移幂等、旧记录缺口、只读回退及跨版本保护。
- [x] 2.2 接入用户和系统事件、主模型及所有辅助调用、外部执行器边界。精确保留请求与分块响应、签名、顺序、终态、错误、媒体与附件各版本。认证秘密不进入对话。
- [x] 2.3 修复所有工具和发言、路由、静默成功及失败分支。持久保存原始参数、校验、实际执行、原件、续页、结果与投递关系。群主、成员、外部、子群、后台和并发分支逐一接入。
- [x] 2.4 在执行、发送、持久化、投递各边界实现失败阻止、未决提示及幂等恢复。禁止自动重放未知副作用。补全缺块、错归属、孤立调用和未闭合终态诊断。
- [x] 2.5 修复 2026-12-26 审计发现的 WIP 持久化、凭据与性能缺陷：
  - `rust/core-host/src/native/store/history.sql`、`rust/core-host/src/native/store/database.rs` 与 `rust/core-host/src/native/chat/ledger.rs`：为 `history_before_edit` 加 `WHEN OLD.seq IS NOT NULL`，并在 `ledger::accept` 中将外部/独立参与者的 `author` 直接随初始 `INSERT INTO messages` 写入（消除新消息与外部消息的幽灵修订，同时使 `history_external_label` 自然生效）；初始化时显式 `DROP TRIGGER IF EXISTS history_before_edit; DROP TRIGGER IF EXISTS history_external_label;` 后重建，且将新增索引放到 `version >= LEGACY_REWRITE` 也会无条件执行的路径（如 `store/history.sql` / `store/work_proof.sql` / `store/database.rs`），确保已升到 v37 的 dev 库实际生效。
  - `rust/core-host/src/native/chat/external.rs` 与 `rust/core-host/src/native/chat/external/acp.rs`：识别 ACP `session/update` 中的 `mcp_register_*`（兼容多前缀）并提前调用 `origin.restrict()`，防止 `headers`/`env` 明文存入 `history_bytes`。
  - `rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/native/chat/history.rs`、`rust/core-host/src/native/chat/legacy/review.rs`：固化 `web_fetch`（`*-content.txt`）与 `load_skill`（`*-skill.txt`）的 spill 原件（含并行只读工具批）并纳入 `recognized`；并行只读批前项出错时不以 `?` 遗漏后续已完成调用的 `tool.result`；`deliver_stored` 重读非附件图片时校验 sidecar 元数据。
  - `rust/core-host/src/native/store/database.rs`、`rust/core-host/src/native/store/work_proof.sql`、`rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/resources/files.rs`、`rust/core-host/src/native/chat/fold/checkpoint.rs`、`rust/core-host/src/native/chat/history.rs`、`rust/core-host/src/native/video_jobs.rs`、`rust/core-host/src/native/chat/group/commands.rs`：开启 `PRAGMA journal_mode = WAL`、`synchronous = NORMAL`、`busy_timeout`，将 SHA-256 / LZ4 / DPAPI 计算移出全局 `core.db` 互斥锁，同时**严格保持 `write_callback` 解析/派发 SSE delta 前逐块完成持久写确认**（禁止延迟内存缓冲）；无条件补齐 `work_audit(work)` 索引、消除 `allow_attachment` 的 `instr` 全表扫描、补 `checkpoint::request` 分区键、防止 `snapshot_at` 因单条损坏阻断读旧快照、移除 `video_jobs::conn` 每次查库 DDL，避免在 `turn.state.chain` 锁内和 Tokio 工作线程做大块同步 I/O。
  - `sidecar/src/model_gateway.cpp`：修复新 `writer` 回调的 0 字节 veto 无法中止 libcurl、`writer(1)` 否决后仍调 `writer(2)`、`writer(2)` 失败漏调 `on_done`、以及超 48 MiB 预算前先写库的问题。

## 3. 摘要与模型记忆

- [x] 3.1 移除覆盖、删除旧摘要及级联抹去依据的路径。原文、修订、两级所有候选、分片、来源依赖、当时输入及引用永久保留，权限与可用状态另记。
- [x] 3.2 按不可变来源、稳定身份和层级事务性排他。冻结已生成段及无收益候选。阻断模板、模型、改名、选段、身份修正、前后台并发及重启引起的整段、局部或重叠重发。
- [x] 3.3 只在系统故障和确未完成同时有证据时恢复缺段。逐一处理发布中断、输出截断、取消、格式错误、迟到和结果未知。保留首败，避免无限重试。
- [x] 3.4 逐次核对成员可见内容覆盖及工具配对。移除超窗及网关重试中丢弃二级摘要、近区结果和必要媒体的路径，预算不足明确停止，提供差额和恢复入口。保留阈值及固定原文规则。
- [x] 3.5 修复失效摘要（`source_proof IS NULL`）死循环拒压：对齐 `rust/core-host/src/compaction_plan.rs`、`native/chat/fold.rs` 与 `fold/checkpoint.rs`，确保已存在 `summary_nodes` 覆盖且永久不可重压的失效段不再每轮排入 `stale`/`rebuild` 产生无限 `rejected` 尝试和错误告警，同时保留原文/可信子层回退与历史原件可查。

## 4. 用户与 CLI 路径

- [x] 4.1 按原群成员历史定位每次主请求、辅助请求、工具、调度和投递。保持默认聊天简洁，CLI 同等可查，区分从未请求、旧记录缺失、不可见、未完成和读取失败。
- [x] 4.2 加入开发版一次性旧会话范围预览、本人执行及等价本机 CLI 校验，并为本次授权提供开发版离线独占维护入口和按原因预览。拒绝自动清理、越权、范围漂移、在途写入和正式版。核对独占附件与共享引用，保留配置和登录。
- [x] 4.3 同步手册、测试技能入口和用户指南，按命名空间补齐工具、客户端、生命周期和新功能的操作分支。核对新增规格自动进入全量清单及归档前后编号。
- [x] 4.4 修复新批次发现的用户汇总误标。核对群主完成事件之前的真实成员交付与本次历史关联，旧确认、缺件、过期和撤回分支不得被放宽。原群原步骤回看验证，不改写历史。
- [x] 4.5 对齐已移除成员历史只读权限与前端/壳边界：放开 `rust/core-host/src/native/chat/history.rs`（`read`）、`rust/core-host/src/native/chat/ledger.rs`（`detail`）与 `rust/core-host/src/native/chat/usage.rs`（`list`）对本群已移除成员（`removed_at IS NOT NULL`）在本地管理通道的只读历史、快照详情与用量查询（仍拒绝跨群、伪造游标及移动端越权），同步更新 `rust/core-host/src/bin/aliasagent/methods.json` 与 `Docs/user-guide/real-context-view.md` 文案，与 `web/src/group/GroupView.tsx` `<History>` 和 `message.query` 一致；为 `web/src/group/History.tsx`（`Original.load`）补折叠/卸载取消与大二进制载荷分页防冻结；补全 `shell/AliasAgent.Desktop/MainForm.cs`（`BindReview`）排空取消与窗体销毁异常防护。

## 5. 独立专项与工程回归

- [x] 5.1 验收前另做六项实施专项，检查生产路径、生成配置、迁移、测试工具、成本与回退。核对不同成员、长度、文件、协议及无文字调用。发现缺陷先修复复审。
- [x] 5.2 工程测试逐字节比较包含空白、Unicode、二进制、交错流、签名与未知字段的输入，验证中断、重启、权限变化和来源损坏。受控故障仅证明恢复机制。
- [x] 5.3 分别核对 L1/L2 完成、失败、未决、无收益、重复竞争、跨层合并与超窗。断言出站次数、无重叠原料、全覆盖、原件一致和不重放，不能只数落库摘要。记录相同工作量下实际写入成本。
- [x] 5.4 用非真实会话的协议测试验证清理边界、共享引用、重复操作与异常中断；不动用户原件、不用模拟代替真实验收。每次实验先由两名独立子 Agent 分审实际题面与验收标准，记录修订和复核。
- [x] 5.5 为 `2.5`、`3.5`、`4.5` 补齐能先红后绿的工程回归：
  - Rust（`rust/core-host`）：断言新建消息与外部消息写入不产生 `history_messages` 幽灵修订且 `history_labels` 冻结外部参与者名；**断言重开已处于 v37 且带有旧触发器与缺索引的数据库时触发器被重建、新索引落库**（防全新建库假绿）；ACP `session/update` `mcp_register_*` 凭据按 `sealed-*` 存储且非明文；`web_fetch`/`load_skill` spill 在 `contexts::dispose` 后原件完整可查且 `legacy/review` 识别无误；并行只读批部分失败不留执行兄弟的 `unresolved`；失效摘要跨轮不新增 `rejected` 尝试；已移除成员本地 `context.history` / `context.detail` / `context.usage.list` 均可只读、移动端/跨群仍拒绝；WAL 模式与逐块确认生效且 `snapshot_at` 跳过单条损坏仍可读旧快照。
  - C++ Sidecar（`sidecar/test`）：断言 `model_gateway` `writer` 0 字节 veto 中止传输、`writer(1)` 否决不调 `writer(2)`、`writer(2)` 失败仍派发 `on_done`、超预算不提前写库。
  - Web（`web/src/group/History.test.tsx`）与 Shell（`shell/test`）：断言已移除成员可只读展开 `<History>`、卸载/折叠中止分页拉取且大二进制不整段转 hex 阻塞；`BindReview` 超时/销毁不挂死且不抛未观察异常。

## 6. 升级核验与一次性旧数据清理

- [x] 6.1 复核[执行记录](execution.md)中已留存的清理前升级读回证据（原群 C1 旧缺口明示、7 个旧摘要节点与迁移保存原件一致、50 群冻结范围及无额外生成），显式保留「升级前不存在逐件校验值、已随 `6.3` 清理完毕不可事后重测」的限制，不补造历史也不重跑清理前读取。
- [x] 6.2 对全部开发版旧根群、子群、旧单聊及关联记录完成只读预览和影响核对。记录范围计数与边界。若存在冲突则不删，禁止操作正式版或切换根。
- [x] 6.3 完成本次明确要求的旧群和旧对话清理并核对结果。依用户本轮明确授权，仅当前 Agent 通过配套开发版离线 CLI 对原冻结集合执行一次。拒绝错根、竞争、漂移和越界，验证原范围事务、文件处置和重复执行保护。常规验收不得删除聊天。核对旧记录、孤儿及独占资源清零，共享资源、新数据、模板、配置、登录、配对与正式版不变。

### 全测 07 发现的缺陷（沿用执行记录编号 8.1–8.3，前置至最终验收前收口）

- [x] 8.1 恢复配对查询逐笔真实派发和未执行原因。正反顺序、拒绝、持久化失败及真实配对分查，保留旧缺口，不回填。
- [x] 8.2 按本人实际模板和授权展示跨群能力边界。检查禁用、子集和委托，不增加权限。按原题验证，区分已看到能力与实际完成跨群协作。
- [x] 8.3 按摘要原件校验依赖，区分无清单旧格式、失效、缺分片、跨群、覆盖错位与损坏。读回、发送检查及历史告警分别复核（工程回归与真实一级读回已通过，剩余真实二级摘要闭环随 `7.3` 完成）。

## 7. 本变更核心真实验收、复审与收口

> **2026-12-26 范围解耦记录（用户明确同意）**：本 change 的收口目标聚焦在无损历史、禁止重复摘要、原件回查与清理核对本身；整仓 3,552 项全产品大回归保留完整手册与不抵扣判据，按 [RoadMap](../../../Docs/RoadMap.md#阶段-d--干净基线上的全产品真实回归与剩余校准项) 移至阶段 C 修完跨端 P0 硬 Bug 后的阶段 D 执行。本节通过仅证明本变更核心范围，不得宣称全产品 3,552 项回归已完成。

- [x] 7.1 保留清理后的唯一开发版新批次与全部新原件，按手册登记本变更核心范围的真实分支、制品版本、端、操作、原件定位与限制；明确标注延至阶段 D 的全产品大回归范围。禁止抽样抵扣、改根或借用正式版。
- [x] 7.2 按核心表用已有获准网关复核普通对话、工具循环（含并行与 spill）、群调度、跨群及外部边界在本次修复后的原件、终态与性能表现。按实际发送、成员和调用核对，控制工具漏记、幽灵修订、凭据明文或未知伪装成功均失败。
- [x] 7.3 核对真实压缩、真实 L1→L2 二级折叠、连续对话与重开（与 `8.3` 合并收口）。从已有可用模板和新群自然积累的实际历史按手册核对原文、两级摘要、重用、失效不重压、阈值及逐次输入。配置变化或重启后重做已完成摘要、跳段或查不到原件均失败。
- [x] 7.4 核对本变更涉及的界面与 CLI 入口（群聊成员视图 `<History>`、已移除成员只读回查、大原件分页、`group.view`、`context.detail`、`context.history`）。CLI 操作配合同一窗口截图，截图不作对话依据。
- [x] 7.5 对齐与阶段 B 活跃 change（尤其是 `simplify-group-tools-from-chat-evidence`）重叠的主规格条款，清理历史过时词条，同步全量测试手册并核对 `python scripts/sync_regression_cases.py --check` 与 `python scripts/check_native_sources.py` 均通过。
- [x] 7.6 对本变更原始要求与 2026-12-26 审计缺陷逐项差集核查，保留全部首败并单独列出延至阶段 D 的全产品大回归缺口。独立后审按原件核实，缺失、失败或未解决阻断不得放行。校验工件，实际归档按阶段 B 顺序并另行按用户授权执行。
