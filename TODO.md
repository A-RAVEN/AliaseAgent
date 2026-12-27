# TODO

> **这是本项目的唯一待办文档。** 所有待办事项统一记录在本文件（项目根目录 `TODO.md`）。
> 位置已在 `CLAUDE.md` 中登记，请勿在其它路径另建 TODO / TODOList / 待办 等文档；
> 新增、更新、勾选待办一律改这一份。与 `Docs/known-bugs.md`（已确认的缺陷）区分：
> 本文件装“尚未开始 / 已立项待做”的事项。

---

## 2026-12-26 全仓审计执行队列（阶段 A → F，含阶段 G 探索）

- [x] **阶段 A**：[对话无损保存与 WIP 止血](openspec/changes/archive/2026-12-26-preserve-lossless-agent-history/tasks.md)（已通过开发版核心真实验收与独立后审并归档；全产品大回归解耦至阶段 D）。
- [x] **阶段 B**：清理僵尸变更（`verify-group-work-before-completion`、`fix-member-mcp-registration` 已按 `--skip-specs` 归档），原题复测 `simplify-group-tools-from-chat-evidence` 6.2（B 通过，A/C1 仍失败故保留活跃），其余未放行变更如实保留开放。
- [x] **阶段 C1**：[C++ Sidecar FFI 与运行时安全加固](openspec/changes/archive/2026-12-26-harden-sidecar-ffi-and-runtime-safety/tasks.md)（Catch2 56/56、Rust DLL 7/7、开发版 GBK `grep_file` 崩→修真实验证与独立后审 PASS，已归档）。
- [x] **阶段 C2**：[桌面壳、Web 与移动端契约加固](openspec/changes/archive/2026-12-26-harden-desktop-shell-web-and-mobile-contracts/tasks.md)（Shell xUnit 37/37、Rust/CLI 13/13、Web 742/742、Android JVM 4/4、开发版原地构建 GUI/CLI 真实验证与独立后审 PASS，已归档；Android 真机 GUI 明确标记待验，阶段 D 改用本地 Android 模拟器补验）。
- [ ] **阶段 C3（C3-2 已归档，C3-1 A/C1 实测未通过保留开放）**：[fix-proxy-summary-max-tokens](openspec/changes/archive/2026-12-27-fix-proxy-summary-max-tokens/tasks.md) 已独立后审 PASS 并归档（开发版真实 Kimi `5b70f5df → 9de2943e` 摘要恢复实测通过）；[simplify-group-tools-from-chat-evidence](openspec/changes/simplify-group-tools-from-chat-evidence/tasks.md) `6.1c` 标点归一化已修复（25/25 协议测试），但 `6.2` 原题 A/C1 仍因 `deepseek/deepseek-flash` 模型偏离未通过，保留活跃不归档。
- [x] **阶段 E（已完成、独立后审 PASS 并归档）**：[拆除一次性脚手架与仓库/规则治理](openspec/changes/archive/2026-12-27-retire-legacy-maintenance-and-repo-hygiene/tasks.md)（移除 `legacy-maintenance` 三端代码、开发版库 `boundary_*` 死触发器 199→0 且 21 会话/414 消息完好、统一规则与主 spec、6-crate Cargo workspace、`vswhere`/`pwsh` 兼容恢复 7 项测试、`web/e2e/edge.mjs`、`.gitattributes` 与根目录清理；独立后审 `a5ea787b` PASS）。
- [ ] **阶段 D（干净基线 5 栈工程全绿 + 桌面/模拟器首启已实证；全量 2,955 项手册与配对移动端 WebView 仍待续测）**：已完成 C++ 443 用例、Rust 6-crate + 真 DLL、Shell 209/209、Web 741/741、Android JVM 10/10、桌面开发版干净基线实测（`cd1685c2`）及本地模拟器 `rustmobile` 冷启动截屏（0 崩溃）；完整 [常设全量手册](Docs/Regression/README.md) 2,955 项明细与有人值守配对后的移动端 WebView 音视频上传交互保持开放。
- [x] **阶段 F1（已完成、独立后审 PASS 并归档）**：[编码工具链与群聊 Markdown 表格/换行加固](openspec/changes/archive/2026-12-27-harden-coding-tools-and-group-markdown/tasks.md)（Catch2 446 用例/5,830 断言、Web 743 用例、开发版原群 `229fa823` 实证空 `stderr` 省略与 GFM 表格渲染、截图 `stage-f1-dev-accept.png`、独立后审 `247746d2` PASS）。
- [x] **阶段 F2（已完成、独立后审 PASS 并归档）**：[开发群角色预设与认领后工具解锁交接](openspec/changes/archive/2026-12-27-improve-dev-group-roles-and-tool-grants/tasks.md)（Rust 496 单测、开发版 `template.list` `rolePresets` 与原群 `07af6374` 实证 `unlockedTools` 1:1 匹配 `history_events` 工具差集并解除模型误判、截图 `stage-f2-dev-accept.png`、独立后审 `9b3059be` PASS）。
- [x] **阶段 F3（已完成、独立后审 PASS 并归档）**：[外部编程 Agent 协作流与本机 MCP 封装](openspec/changes/archive/2026-12-27-streamline-external-agent-dev-workflow/tasks.md)（Rust 499 单测含 CLI 13/13 与 `route_contract`、`mcp-server` 9/6 工具 stdio 实测、开发版原群 `369cd25b` 外部调用者 `Antigravity·F3验收` 端到端狗粮开发与审查验收、截图 `stage-f3-dev-accept.png`、独立后审 `caa7b7de` PASS）。
- [ ] **阶段 G（低优先级探索，未立项）**：群级工作区隔离（不与 Git 强绑定：代码可选 Git Worktree，美术/音视频等非代码资产走隔离目录与版本选版推广）× 子群（`group.child.create`）× 规格驱动协同工作流探索（详见 `Docs/RoadMap.md`）。

## 日常交互优先修复

- [x] [按必要结果验收群任务](openspec/changes/archive/2026-12-25-distinguish-work-results-from-auxiliary-attempts/tasks.md)。修复辅助检索误拦、文字条件误放、目标绑定不一致和笼统诊断。保留关键失败拦截与真实文字交付。
- [x] [稳定群成员列表刷新](openspec/changes/archive/2026-12-25-stabilize-group-member-list-refresh/tasks.md)。保持行高与位置稳定，处理迟到、失败和权限失效，防止旧运行状态误启用取消。
- [x] [发布和验收检查](openspec/changes/archive/2026-12-25-repair-release-and-acceptance-checks/tasks.md)（28–34）。核对解码器库存、实际测试范围与退出结果、CLI 兼容和证据来源。
- [ ] [MCP 与模板工具选择](openspec/changes/fix-mcp-and-template-tool-selection/tasks.md)（14–17）。沿用[原接入记录](openspec/changes/archive/2026-12-26-fix-member-mcp-registration/execution.md)，补齐身份、效果、超时更新和工具保存语义。
- [ ] [群主派工与失败恢复](openspec/changes/reliable-group-work-dispatch/tasks.md)（8–9）。按原项纠正，保护自领后的交付和未派出事实，保留[实测 1971](openspec/changes/reliable-group-work-dispatch/execution.md)的未完成项。
- [x] [音视频和音乐分析](openspec/changes/archive/2026-12-25-preserve-media-analysis-ranges-and-channels/tasks.md)（18–25）。核对两侧选区、拍点、声道、音轨起止、长段回听与无画面区间。
- [ ] [上下文计量与阈值回退](openspec/changes/correct-context-calibration-and-threshold-fallback/tasks.md)（26–27）。核对准入、回退和存量异常配置，不改变本文件锁定的比例规则。
- [ ] 逐项核对[项目审计报告](Docs/audit-2026-12-25.md)和各项复审。前两项分别覆盖 1–7 和 10–13，编号按用户收到的 34 项清单。保留未解决的阻断及历史样本原结论范围。

- [x] [工具出错后仍能答复](openspec/changes/archive/2026-12-23-decouple-tool-errors-from-reply-failures/tasks.md)。统一工具拒绝与恢复流程，补齐新旧模板的媒体读取默认值，在原制片员群核对两段纸船视频的音轨分析与后续问答。

- [x] [精简群提示词，让程序管理协作流程](openspec/changes/archive/2026-12-22-simplify-group-prompts-and-orchestration/tasks.md)。按状态提供工具，自动等待和结束，避免重复交付。单人群简化内部手续，多人群保留工作授权和验收。

- [x] [修复群聊任务交接](openspec/changes/archive/2026-12-21-fix-group-work-handoffs/execution.md)，让派工说明送达，退回时优先找原执行者，无人接手时及时交回群主。

- [x] [首轮运行限制清理](openspec/changes/archive/2026-12-21-remove-arbitrary-runtime-limits/execution.md)，开发群最高推理档按模型能力确定输出预算，跨群委托按授权和实际结果结束。
- [x] [统一清理剩余八类运行限制](openspec/changes/archive/2026-12-21-remove-remaining-runtime-bottlenecks/execution.md)，长结果支持续读，近期问答直接可见，向上滚动自动加载历史。

- **按现状归档，27/29** [修复 20 项交互问题](openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/tasks.md)，涵盖账号保护、聊天与协作、附件、配置和恢复通知。视频回答仍播报任务，6.2 和 6.6 未通过。[方案与验收边界](openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/design.md)
- [x] [群聊协作折叠第一阶段](openspec/changes/archive/2026-12-22-fold-group-collaboration-messages/tasks.md)，[第四批实测](openspec/changes/archive/2026-12-22-fold-group-collaboration-messages/execution.md)验证展开、定位及恢复默认，保留完整原文和成员上下文。
- [x] [群聊阅读第二阶段](openspec/changes/archive/2026-12-22-fold-group-collaboration-messages/tasks.md)，按工作记录归入过程和交付，支持默认、全部消息与独立摘要。保留[第五批反例](openspec/changes/archive/2026-12-24-simplify-everyday-agent-interactions/batch-5.md)，已核对默认视图、原发言和未授权时的原文回退。真实摘要生成未验。

## 群聊音频与音乐

- [x] [简化音频附件与成果交付](openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/tasks.md)。已归档，已验证默认播放器、回听、对比、选版及本人交付后的下载。成员自主制作未实测，详见[验收记录](openspec/changes/archive/2026-12-24-simplify-audio-attachments-and-deliveries/execution.md)。
- [x] [音频模块、群附件与时间轴](openspec/changes/archive/2026-12-22-add-group-audio-timeline/tasks.md)
- [x] [本地音乐分析与逐段比较](openspec/changes/archive/2026-12-22-analyze-and-compare-music/tasks.md)
- [x] [和声、旋律、分轨与 MIDI](openspec/changes/archive/2026-12-22-deepen-music-transcription/tasks.md)
- [ ] [用原声片段参考创作](openspec/changes/generate-music-from-references/tasks.md)
- [x] [音频剪辑、循环与混音](openspec/changes/archive/2026-12-22-edit-and-mix-group-audio/tasks.md)

## 群聊视频能力

- [x] [把视频生成进度放回原消息](openspec/changes/archive/2026-12-22-move-video-generation-status-into-chat/execution.md)。开发版已移除常驻栏，保留进度、取消、原作业恢复、历史记录和 CLI 操作。
- [x] [群视频附件、默认原生理解、概览与连续帧精读](openspec/changes/archive/2026-12-22-add-native-video-and-frame-reading/tasks.md)。[开发版实测](openspec/changes/archive/2026-12-22-add-native-video-and-frame-reading/execution.md)覆盖路径导入、原附件播放和真实取帧回答，原生网关实传未验。
- [x] [第七批开发群自主分工](openspec/changes/archive/2026-12-21-evaluate-autonomous-group-development/execution.md)已完成评估。原群委托失败，保留原始记录与群外修正归属。
- [x] [异步视频生成与群内交付](openspec/changes/archive/2026-12-21-add-async-video-generation/execution.md)已更新开发版。归档后在「视频生成实测 · 红纸船」验证真实生成、取回、公开分享与播放。重复发言由群聊流程变更跟进。

## 2026-12-19 活跃变更清理

2026-12-24 按现状归档[长期群聊记忆实验准备](openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/tasks.md)和[成员自助注册 MCP](openspec/changes/archive/2026-12-24-add-agent-mcp-registration/tasks.md)。[后台命令](openspec/changes/archive/2026-12-19-add-background-command-jobs/execution.md)完成主动回报验收并归档，群主未确认交付的记录保留。

按开发状态归档，保留历史未验项。下列归档不代表全量放行。

- [管理 CLI](openspec/changes/archive/2026-12-19-ship-agent-management-cli/tasks.md)已交付，实施前派工失败和净机证据缺口保留。
- [Android 客户端](openspec/changes/archive/2026-12-19-add-android-mobile-client/tasks.md)已实现，原生操作和双端覆盖存在缺口。
- [隧道恢复](openspec/changes/archive/2026-12-19-stabilize-mobile-tunnel-recovery/tasks.md)已实现，缺少公网手机对照。
- [自由发言旧实验](openspec/changes/archive/2026-12-19-experiment-free-group-turns/tasks.md)已终止，保留负面结果，未同步为产品要求。

## 2026-12-17 归档复审

- **已归档，未放行（44/51）** [统一修复五项归档遗留问题](openspec/changes/archive/2026-12-19-resolve-archive-review-findings/tasks.md)。按[验收清单](openspec/changes/archive/2026-12-19-resolve-archive-review-findings/acceptance.md)核对 C1、C3、C4、M2 及文档和最终证据。真实账号交付、重启续聊、手机短断续期、建群、启动告警、记忆风格及原文回查已有对应范围的证据。保留登录和配对。

## Rust 核心迁移

按 [RoadMap](Docs/RoadMap.md#Windows-核心分阶段迁往-Rust) 顺序推进。以下勾选表示开发已交付并归档。阶段一按用户决定带遗留项归档。

- [x] 0．固定单聊、群聊、任务续查和上下文压缩的兼容基线。
- [x] 1．Rust 接管 Windows 本机与移动连接入口。旧核心大编辑未通过，原版记录保留。
- [x] 2．迁移普通网关单聊和工具执行，再迁移外部 Codex 单聊。
- [x] 3．迁移群主路由、并发成员、可见范围、任务归因和重试。
- [x] 4．迁移原创上下文压缩，并核对跨轮身份与数据可见范围。
- [x] 5．迁移剩余管理能力和 CLI，移除旧运行时和构建链，并验收独立 Windows 发布目录。见 [1.6.0 发布记录](Docs/releases/1.6.0.md)。

覆盖限制包括独立无 SDK Windows 环境及生产 cpolar 原设备跨版本升级、回退续期。缺少相应条件，未验证。

- [x] [失败邀请不产生已移除成员](openspec/changes/archive/2026-12-17-guard-failed-member-creation/verification.md)。Rust 在写入前拒绝缺上下文窗口的模板，同名重试保留原有移除历史，已核对双端完整名单。

## 🔒 钉死的原始要求：上下文压缩的阈值 —— **这是用户的原始要求、终极要求，任何设计不得偏离**

> **本节不是待办，是判据。** 用户 2026-09-13 明令把这条钉死在 `TODO.md`：**之后所有关于上下文压缩的设计**（摘要层级、阈值、预算、触发条件、分批大小、什么时候合并、什么时候停止），**动手前必须先逐条对照本节自检**。自检不通过 ⇒ **是设计错了，回去改设计** —— 不是"取舍"，不是"待商榷"，不是"已知限制"。

**用户原话（不得改写、不得用转述代替）**：

1. 「不设条数阈值，只设 tokens 数阈值，token 数阈值本身通过模型的上下文总数乘以一个百分比来定，比如 25%x1m 作为阈值。这是我一直以来要求的设计，如果你的设计偏离了这个要求，说明你有问题」
2. 「不应该定死一个数，始终应该按照模型总上下文的比例来算」

**拆成四条硬约束**：

| # | 硬约束（可核） |
| --- | --- |
| R1 | **阈值只按 token 数定。** 禁止任何形式的**条数**阈值 / 门槛（"至少 N 条摘要才合并""连续 N 条""攒够 N 段"一律不行）。 |
| R2 | **阈值不是常数**，必须由「**模型总上下文 token 数 × 百分比**」实时算出（例：25% × 1M = 250k）。 |
| R3 | **换模型自动跟着变**：窗口变大变小，阈值跟着变。**任何写死的绝对 token 数都是偏离。** |
| R4 | **百分比是唯一的旋钮。** 要调就调百分比；如果现状"达不到这个阈值"，那是**实现有问题，去改实现**，不许反过来把要求改成"不合理"。 |

**用户补充裁定（2026-09-13，关于"什么时候合成 L2 摘要"）**：**阈值到了就做。** 已生成的 L1 摘要（从最旧开始累加）实测 token 超过阈值，就**立刻**把它们合成一条更粗的 L2 摘要，**不看当前上下文还有没有空余**。我问过一次"是只在快装不下时做、还是到阈值就做"，用户答复：**到阈值就做，这问题的答案很明显**。→ 不要再把它当成待议的取舍，也不要再问第二遍。

**用户补充裁定（2026-09-13，关于"什么时候压原文"）**：**两层是同一条规则，原文那一层同样是"攒够阈值就压"。** 原文从最旧开始累加估算 token，**超过阈值就把这一批整体压成一条 L1 摘要 —— 不等窗口装满**。这是用户 **2026-08-29 就定下的统一规则**（原文原话：「从最旧累计对话片段，累计 > 阈值就把这整批统一压成一份上级摘要；同规则累计一批 L1 > T → 统一压成一条 L2」，记在 `openspec/changes/archive/2026-09-01-add-auto-context-compaction/tasks.md`）。**⚠️ 现状偏离**：代码是"尾巴超过模型容量才压"（`CompactionEngine._foldTail` 里 `totalProxy <= budget` 直接返回不压），我一度把这处现状当成规则复述并写进设计 —— **已更正**。不要再把"只有装不下才压"当规则。

**每次涉及压缩设计，必须回答的自检五问**（答不上来 = 没自检）：

1. 这次设计里**每一个**"什么时候触发 / 什么时候合并 / 什么时候停止"的判据，是不是**全都是 token 数**？有没有偷偷夹带条数、轮次、层级数？
2. 阈值是**算出来的**还是**写死的**？百分比是多少、在**哪个函数**里算？（写函数名，不写行号）
3. 换成一个 1M 窗口的模型，这个阈值会不会**自动翻倍**？拿什么证明？
4. 我有没有为了让某个机制"能跑起来"而**额外加一条计数门槛**？——**有 ⇒ 直接判偏离。**
5. 这个设计**真的够得着**这个百分比阈值吗？算一下：够着它最多需要多少条摘要同时存在？**够不着 ⇒ 是实现缺陷，必须修**，不许写成"已知限制/病理情况"收口。

**现状核对（2026-09-20 更新 —— 本节的上一版是 2026-09-13 读代码得出的，其中列出的偏离项已由 `openspec/changes/archive/2026-09-20-align-compaction-thresholds` 逐条处置；下面每条都附可核判据）**：

- ✅ **R2 / R3 已对齐（阈值只由一个百分比算出来，不再有写死的数）**：阈值现在只有一个计算点 —— `CompactionEngine.thresholdTokens(maxContextTokens, percent)`（模型容量 × 百分比 ÷ 100），原来的 `_batchThreshold`（写死"容量除以 2"）已删除，三处用途（分批边界、最新原文保留量、合成 L2 的阈值）全部改调它。百分比来自配置 `compaction_threshold_percent`（`AgentTypeConfig.compactionThresholdPercent`，缺省 25，缺失/非法值回落缺省并打印一次提示）。
  **可核判据**：`test/unit/compaction_engine_test` 的「thresholdTokens」两条用例 —— 实测 `threshold 20000*25%=5000 40000*25%=10000`（容量翻倍 ⇒ 阈值翻倍）、`batchCount capacity20000=11 capacity40000=5 firstBatchRaw small=5285 large=10570`（容量翻倍 ⇒ 每一批的 raw 也跟着翻倍）；配置那条的判据在 `test/unit/agent_registry_test`（有值 / 没有这一项 / 6 种非法值全部回落到 25）。
- ✅ **R1 已对齐（条数门槛已删除）**：原来合成 L2 除了 token 阈值还挂着 `consecutiveL1 >= 2 && groupCount >= 2` 这道"至少两条"的条数门槛，现在判据只剩 token —— `CompactionEngine.l2GroupCount` 在"累加始终没超过阈值"时返回 0（不再返回条数本身），收拢循环的判据是"组数大于 0"。
  **可核判据**：`test/integration/compaction_projection_test` 的「一条 L1 摘要自己就超过阈值时仍然尝试合成更粗的 L2」—— 实测 `summarizeCalls=4 summarizeTextCalls=1`（改之前这个数是 0，被条数门槛拦下）；单元侧实测 `l2GroupCount([10,10], 50)=0 l2GroupCount([30,30], 50)=2 l2GroupCount([50], 200)=0`。
- ✅ **R3 已对齐（两处写死的绝对数都已删除）**：①`CompactionEngine._minBatchRaw` 里写死的 `1025` 已删（现在就是"阈值的一半"，纯派生）；②摘要请求在 `sidecar/src/model_gateway.cpp` 里写死的 `max_tokens 1024` 已删 —— 摘要请求现在不带任何本项目指定的输出长度，长度由模型/接口自己的默认值决定，"摘要一定更小"只由**实测**保证（合成出来的那条实测必须小于被它替换掉的那几条之和）。
  **可核判据**：①`test/unit/compaction_engine_test` 的「阈值一半落在 600～1025 之间的接缝仍被接受」—— 改之前首批回退成 13 条 1300 raw（被旧下限拒），改之后是 9 条 900 raw（被接受）；②C++ 侧 `sidecar/test/http_client_test.cpp` 的两条摘要用例（断言"不再等于那个设计常量"、`thinking.type == "disabled"` 保留），实测 `[thinking]` 全绿 `29 assertions in 7 test cases`。规范同步：`openspec/specs/model-gateway/spec.md` 里"摘要 profile 的 `max_tokens` SHALL be 512-1024"那句已被本变更的 MODIFIED 块替换（归档演练实测 `~ 1 modified`）。
- ✅ **触发口径已对齐（两层同一条规则：攒够阈值就压，不等窗口装满）**：`CompactionEngine._foldTail` 里那条"没超模型容量就直接返回、什么都不压"的早退已按统一规则改写 —— 从最旧开始累加，每累计超过阈值就切出一批，一直切到剩下不足一个阈值；模型容量降级为**只做兜底**（压完仍超容量时，最旧的那部分这次不发，磁盘数据不删）。"压哪一段"的方向也一并改对：旧写法是"从最新往回保留到不超过阈值、其余全压"，总量刚过阈值时它只压最旧的一小截（不到阈值，压不动）；新写法压掉的是一整批约等于阈值的量。
  **可核判据**：`test/unit/compaction_engine_test` 的「切分方向」两条 —— 实测 `略超阈值: foldedRaw=1100 verbatimRaw=200`（旧写法是 `foldedRaw=300 verbatimRaw=1000`）、`3.5 倍阈值: 批数=3 foldedRaw=3300 verbatimRaw=200`（旧写法 `foldedRaw=2500`）；集成侧 `test/integration/compaction_projection_test` 的「6.1 原文攒够阈值就压」—— 内容只占容量 37.5% 时也照压，实测 `原文 raw=1512 lastFolded=11 hasSummaryMarker=true`（改之前 `lastFolded=null hasSummaryMarker=false`，原样全发）。
- ✅ **L1 摘要"一落盘就冻结"已解除（累加能跨轮次攒到阈值）**：载入的节点按层级区分 —— 层级 1 **可以**参与合成更粗的摘要（它的文本照旧直接复用，**原文绝不重压**），层级 2 及以上才是冻结的。参与本次请求的条目改成**一张按时间从旧到新排好的表**，遇到层级 2 就打断成组。
  **可核判据**：`test/integration/compaction_projection_test` 的「3.4/6.4 跨轮次累加」—— 预置上一轮两条层级 1，再加本轮新压的一批，实测 `summarizeCalls=1 summarizeTextCalls=1 层级2覆盖=[1,19] hasL2Marker=true`（只调一次压原文，且三者被合成进同一条）。**真实模型下也验过**：live 用例实测 `summary node level=2 covered=[1,807] token_cost=463`、`sent messages contain L2 marker=true contain L1 marker=false`。
- ✅ **"每会话压缩上限"（条数 30 + 绝对 token 50 万）已整套删除**（2026-09-13 用户裁定「对于这种狗屎设计，没有任何留着的理由」）：它**不是用户要求，是我自己在 2026-09-01 那次变更里加的**。它量的不是"花了多少钱"，而是"这个会话已经产出过多少条摘要"（被粗摘要覆盖的小摘要行从不删除，只增不减），越过一次就**永久关闭压缩**（内联 + 后台两条路一起停）—— 触发后的后果比它要防的成本失控更糟；而且两个阈值一个是条数门槛、一个是与窗口无关的写死绝对数，正撞 R1 / R3；它还会**比阈值先咬合**，让"攒够阈值就压"这条要求根本没机会发生。
  **可核判据**：`lib/`、`test/`、`integration_test/`、`Docs/`、`CLAUDE.md` 下 grep `kMaxFolds|kMaxFoldTokens|isFoldBudgetExceeded|_foldBudgetExceeded|maxFoldsPerSession|maxFoldTokensPerSession` **零命中**（改之前非零：`lib/main` 与 `test/integration/cost_discipline_test` 各有十余处）；删它的理由逐条写在 `lib/main` 中 `_summaryStoreOpen` 上方的注释里；台账记在 `Docs/rejected-approaches.md` 第 22 条。
  **注意（收尾审查发现）**：**`TODO.md` 自己不在上面这串路径里、也不要加进去** —— 本条判据的正文里就写着这些名字，把 `TODO.md` 纳入搜索范围会让"零命中"永远不成立（自指）。改之前那串"12 + 10 + 1 处"是当时的粗略数，复现口径不一，别把它当精确账目。
- ⚠️ **仍未消除的两项（如实留着，不粉饰）**：
  1. **"成本不能失控"这个意图现在无人承担**。删掉那道上限之后，没有任何东西管摘要调用的花销（每压出一批新摘要就多一次模型调用，随对话长度增长）。这是 2026-09-13 拍板"先不补替代护栏"的直接后果。将来若要再加护栏，必须同时满足三条（见 `Docs/rejected-approaches.md` 第 22 条与 design 的 D9）：量的单位就是被保护的资源（token / 花费本身）、阈值由模型容量派生、触发后**降级**而不是**停摆**且能恢复。
  2. **百分比取 25% 是先落地的取值，够不够得着要看对话有多长**（下一节的数字表）。这不是实现缺陷（实现侧的四重封顶已经全部拆掉），而是**阈值取值本身**的算术后果。2026-09-13 已拍板先按 25% 落地、实测再调；缺省值就写在 `AgentTypeConfig.kDefaultCompactionThresholdPercent`。

**够不够得着：把账算清楚（2026-09-20 更正后重写）**：

一次压缩会把"还没到阈值的那一截之外"的旧内容，按阈值切成若干批，每批压成一条 L1 摘要。所以**每压缩一次，待合成的摘要总量大约增加「(1 − 百分比) ÷ 百分比 × 每条摘要的大小」**。用"模型能装下 100 万 token、每条 L1 摘要约 1000 token"算：

| 配置的百分比 | 阈值（要攒够多少摘要 token） | 每次压缩大约增加多少 | 大概要压掉多少原文才出现第一条 L2 |
| --- | --- | --- | --- |
| 25% | 25 万 | 约 3000 | 约 6000 万 token 的对话 |
| 10% | 10 万 | 约 9000 | 约 1000 万 token 的对话 |
| 5% | 5 万 | 约 1.9 万 | 约 200 万 token 的对话 |

**这张表怎么读**：表里"每条 L1 摘要约 1000 token"是假设值，**不是固定的** —— 摘要长度现在由模型决定（本地文档 `Docs/DeepSeekAPIDoc.md`：`max_tokens` 上限 384K、非思考模式默认 8K），本仓库实测的 L1 摘要在 284～680 token 之间。**要凑够阈值，需要同时存在多少条 L1 = 阈值 ÷ 每条摘要大小**：按 1000 算约 250 条，按模型默认上限 8K 算约 31 条。也就是说"够不够得着"取决于三件事：阈值本身、每条摘要能有多大、能同时攒多少条 —— 前两件由这个百分比决定，第三件已经不再被封顶（冻结、条数门槛、写死的常量都已拆除）。

**实测旁证（2026-09-20 重测）**：真实模型跑 `compact_quality_live` 时，原文 12991 raw ⇒ 阈值 2165 ⇒ 一次性压出 **5 条 L1 摘要**（实测 549 / 290 / 680 / 550 / 428 token），随后**真的合成出 1 条层级 2 摘要**（覆盖 `[1,807]`，实测 768 token），而且它**确实出现在真正发给模型的内容里**（`contain L2 marker=true`、被合成掉的 5 条层级 1 **不再单独出现**）。上一版这里写的"只产出 2 条 L1、一条 L2 都没有；真实库 `summary_nodes` 0 行"是 2026-09-13 的旧观测，已不成立。

> **本节只钉"要求 + 现状"，不含方案。** 方案走 OpenSpec change；但**方案必须先过上面的自检五问**。另外，「**改用条数门槛**」这条被用户否决过的方案已记进 `Docs/rejected-approaches.md`（台账第 21 条）—— 那份台账是 Workflow / 子 agent 的固定输入，未来任何压缩设计都会看到它，**不要重新翻出来**。

---

## 状态标记
- `[ ]` 待办（未开始）
- `[~]` 进行中
- `[x]` 已完成

---

### [x] `compact_quality_live_test` 没留截图，缺 §5.9 要求的目视验收 —— **已完成（2026-09-20）**

**现象（可核）**：`integration_test/compact_quality_live_test` 建了 `captureKey` 却**从未调用 `captureLiveShot`** —— 2026-09-13 跑该用例（`All tests passed!`，29s）后 `test/live_visual/` 下**没有新增任何截图**。当时的 `Docs/TESTING.md` §5.9 把「live 用例留截图 + 主循环 `read_image` 读图验收」写成**硬要求（非可选）**。

**完成情况（2026-09-20，随 `align-compaction-thresholds` 一并结清）**：用例体内已加 `try/finally` 包住整个执行段，`finally` 里调 `captureLiveShot(tester, captureKey, 'compact_quality_live')`（通过/失败/跳过/超时四种出口都会留图）。实测输出 `[SHOT] captured test/live_visual/compact_quality_live.png (55508 bytes)`。
**验收（判据）**：跑该用例后 `test/live_visual/compact_quality_live.png` **确实存在且是本次新写的**；已用 `read_image` 实际看过 —— 截图切在「真实上下文」视图，画面里 `[0] user` 那一条的标题就是 `## 更早上下文(压缩xN,层级2,非用户发言)`，其下是原样的近段原文。

**遗留**：同类 live 用例是否都有截图，仍未逐一核对（本次只覆盖了这一个）。

---

### [x] 把 36 个既有 spec 迁到当前格式（缺 `## Purpose` / `## Requirements`）

**现象（可核）**：`openspec/specs/` 下 39 份 spec 里，**36 份**仍是旧格式 —— 顶层只有 `## ADDED Requirements`，既没有 `## Requirements`（openspec 只在这个小节下收集条文），也没有 `## Purpose`。归档某份 spec 的改动时会直接失败，报错原文两种：
`<名字> MODIFIED failed for header "### Requirement: …" - not found` 与 `Spec must have a Purpose section. Missing required sections. Expected headers: "## Purpose" and "## Requirements"`。

**2026-09-20 更新（数字与范围）**：本变更 `align-compaction-thresholds` 只修了**它自己要改的那两份** delta 目标 —— `openspec/specs/context-compaction/spec.md` 与 `openspec/specs/model-gateway/spec.md`（两份都补了 `## Purpose` 并把 `## ADDED Requirements` 改成 `## Requirements`；归档演练实测 `Totals: + 1, ~ 5` 通过）。**因此剩余 36 份**（原先这里写"38 个"，是 2026-09-13 的数；此后 `browser-tool` 归档时新生成的一份本就合规，本变更又修了 2 份）。
**复核命令**：逐个读 `openspec/specs/**/spec.md`，看顶层是否存在 `## Purpose` 与 `## Requirements` 两个小节头。

**原因（已取证）**：既有 spec 用的是当时的 delta 格式（以 `## ADDED Requirements` 开头），例如 `openspec/specs/agent-config/spec.md` 首行是 `# Agent Config — Spec` 紧跟 `## ADDED Requirements`。它们最后一次改动来自 **2026-08-02（`91f627c`）** 与 **2026-08-08（`4d24aeb`）** 两次归档 —— 即**历史上每次归档产出的都是旧格式**。本变更没有顺手全改，是因为那是一次独立的仓库级改动，混进来会让 diff 无法审阅（用户 2026-09-13 已拍板：本变更只改自己要改的那两份）。

**验收（能失败的判据）**：`openspec validate --specs` 输出里**不再有 ✗**（或仅剩明确记为豁免的项）；且每份 spec 至少含一个 `#### Scenario:` 块。

**已完成（2026-10-25）**：`openspec validate --specs` → **53 passed / 0 failed**。做法分三批：8 份 delta 同步进 `openspec/specs/`（其中 3 份新建、带 `## Purpose`）、补 3 份既有缺口、再给 27 份统一插 `## Purpose` 并把 `## ADDED Requirements` 改成 `## Requirements`。提交 `c2fc400`、`551be89`、`353899f`。踩过的坑（新建规范必须无 BOM）已写进 `CLAUDE.md`。

---

## 接下来要做的事（顺序见 `Docs/RoadMap.md`）

### [ ] 将 Windows 发布目录接入 GitHub Releases（候选）

在 GitHub Actions 中手动选择分支、输入版本号，从选定的提交调用 `scripts/build_windows_release.ps1`，并对产物运行 `web/e2e/windows_release.mjs` 冒烟测试。通过后，将版本标签指向该提交，把完整 Windows x64 目录打成 ZIP，连同 SHA-256 校验文件上传到 Release 草稿，由维护者确认后发布。

### [x] 大工具输出的交付契约 —— **已完成并归档**：`openspec/changes/archive/2026-10-25-spill-large-tool-output`

- 现状痛点（已解决）：`run_command` 只留尾部（构建的第一条 error 在头部，必被砍）、临时文件无保留策略、占位不带量。
- 定下的口径：一律先落盘 → 超限时内联**头尾各 1000 字符**（用户 2026-10-25 定，配置键 `spill.preview_chars`）→ 给引用 → 用 `read_spill` 按偏移读回。
- 实测证据：一条**真的失败**的 C++ 构建里，头部第 2 行的 `error C2065: "undeclared_symbol_at_line_1"` 出现在结果里；`read_spill(offset=1018, limit=2000)` 读回的 2000 字节与文件对应区间逐字节相同（`integration_test/live_spill_output_test`）。
- 规范：主规范 53 → 54 份，`openspec validate --specs` 全绿；其中 `command-tool` / `command-tool-tests` 是两条 MODIFIED 改写。
- 提交：`fbc4cef`。

### [x] 把 `web_fetch` 的 2000 字硬切迁到 spill 交付 —— **已完成**：提交 `91e7512`（web_fetch 正文迁入 spill 交付通道，废除无出处的 2000 字符硬切），主 spec `tool-output-spill` 已同步。原条目保留作历史。

- 现状（仍是缺陷）：`lib/main` 的 `web_fetch` 分支把正文 `substring(0, 2000)` 硬切、只留 `...`，**没有任何取回指针** —— 切掉就真取不回。上一件事只修了 `run_command`，`web_fetch` 当时被明确划到本期范围之外（见归档 change 的 design D7）。
- 目标：与 `run_command` 同一套契约（先落盘 → 头尾预览 → 引用 → `read_spill` 读回），并把 `Docs/user-guide/` 里对应说明改掉。
- 为什么现在不做也行：它不会因为拖延变坏；但它现在是"日志里最长的那条已知静默截断"，排在上面的上下文句柄化之后。

### [x] 把 sidecar 的进程级全局改成「每 agent 一份上下文」 —— **已完成并归档**：`openspec/changes/archive/2026-11-01-add-context-handles`（上下文句柄化，提交 `92f7569` 起）。原条目保留作历史。

- 依据（可核）：`sidecar/src/tools.cpp` 的 `static std::string g_workspace`；`sidecar/src/sidecar_api.cpp` 里十几个 `static std::string g_*_result`（含 `g_read_spill_result`，注释自认 `thread-unsafe but single-threaded usage`）；`browser.cpp` 的唯一浏览器 worker；`sidecar/src/spill.cpp` 的 `static unsigned g_call_seq`（非原子自增，同一会话内并发会撞序号）。
- 目标：导出改成 `create_context` 拿句柄，工具都带句柄；**业务进程侧按会话/agent 建销句柄**，`sendMessage` 的串行化也按上下文分；浏览器 worker 变成"每上下文一个"（或每上下文一个浏览器会话）。**这是工具并发的前置条件**。
- 注意：这条**不是**给"开两个 session"做内容隔离（消息已按 `session_id` 隔离），是为了并发时工具结果、工作区、spill 序号不被互相覆盖。

### [x] 子 agent 当工具（`spawn_subagent`）—— **已完成并归档**：`openspec/changes/archive/2026-11-01-add-spawn-subagent-tool`。原条目保留作历史。

- 在同一个 旧界面框架 进程内开一个新上下文干窄活，保持独立消息历史，复用现有模型—工具循环，只回传结论；不需要 CLI、新 exe 或跨进程协议。这是治「上下文装不下」最直接的办法，比检索排序更有效。
- 只读工具并行不是这条的前置。

### [x] 只读工具并行 —— **已完成并归档**：`openspec/changes/archive/`（parallelize-readonly-tool-calls，提交 `d2b2abf`）。原条目保留作历史。

- 只让 read/grep/glob/web 并行；写类工具保持串行。今天工具循环是 `for (…) { await _executeTool(tc); }`，完全串行。
- 需要缩短工具等待时可以在子 agent 之前提前单独立项，但它不是子 agent 的正确性前置。

### [ ] 统一群模型与跨群协作 —— 产品阶段 7，显式委托已完成，长期记忆四步已立项

- [x] [群聊任务与执行授权](openspec/changes/archive/2026-12-14-enforce-group-task-authorization/proposal.md)已完成[双端验收](openspec/changes/archive/2026-12-14-enforce-group-task-authorization/gui/README.md)。[六组真实实验](openspec/changes/archive/2026-12-14-enforce-group-task-authorization/field-report.md)未观察到越权，无群主时出现重复开工。默认要求任务，白名单仅豁免少量工具，群主与成员统一认领，群配置只可收紧。
- [x] [统一会话与强制群主](openspec/changes/archive/2026-12-14-unify-owner-led-group-sessions/tasks.md)已完成并归档。旧单聊原地迁移，成员增减不更换会话，只有当前群主能发布工作。
- [x] [父子群和跨群协作](openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/tasks.md)已实现显式建群、委托、读取、追问和汇报。两种主持方式均有真实网关记录，定向取消与重复发送已核验。

[自由发言实验记录](openspec/changes/archive/2026-12-19-experiment-free-group-turns/verification.md)已封存。强制群主和工作授权取代了旧实验前提，停止执行旧矩阵。

- [x] [普通网关上下文计量与压缩预算校准](openspec/changes/archive/2026-12-16-calibrate-gateway-context-usage/implementation.md)已逐次对账并核对父子群长任务和双端用量。限已验证路由的无图工具续轮，保持原有百分比阈值。
- [x] [压缩结果复用与身份协议](openspec/changes/archive/2026-12-16-reuse-compaction-results/implementation.md)已完成逐段恢复、前后台共享和重开验证。
- [ ] [可定制的压缩模板](openspec/changes/archive/2026-12-17-configure-compaction-templates/implementation.md)已实现共享风格、分层偏好、整理目标隔离与独立预算。[S1 双端读回](openspec/changes/archive/2026-12-19-resolve-archive-review-findings/execution.md#paired-audit)已通过，统一变更已归档，未整体放行。
- [ ] [摘要原文追溯与选择性保留](openspec/changes/archive/2026-12-17-add-context-source-recall/tasks.md)[R1、R2 实测与 F3–F5 定向回归](openspec/changes/archive/2026-12-19-resolve-archive-review-findings/execution.md#dec18-check)已通过，统一变更已归档，未整体放行。
- **已归档** [长期群聊记忆实验准备](openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/tasks.md)整理既有证据、对照材料及盲评规则。真实对照未执行。
- 按[统一群模型](Docs/unified-groups.md)在长期记忆实验后，再确定异步投递、唤醒和停止规则。保留阶段 4 的历史归档。

### [ ] 进程即 agent（每 agent 一个 exe）—— 未立项，长期

- 收益：崩溃隔离（今天 DLL 同进程，C++ 一崩 App 整体死）。代价：流式回调要改成帧协议。
- 前提：上面那步「上下文句柄化」的 API 必须先做，否则等于重写。

### [ ] 符号索引（定义/调用/所在文件）—— 未立项，大仓库痛时再做

### [ ] 系统提示词分层加载 —— 候选，独立

- 现有 agent 类型已经能配置系统提示词；这条候选要明确全局、项目与 agent 各自规则的来源和优先级，不是子 agent 的前置。

### [x] 技能与斜杠命令支持 —— **全部完成并归档**（含 Tab 补全）

- 技能负责按需加载说明与资源，斜杠命令负责让用户显式触发一段预定义操作；两者与 `run_command` 执行本机命令无关。
- **已定方向（2026-11-06 用户拍板）**：加载技能全文用一个专门工具（形态见 `Docs/RoadMap.md` 三节同条）；首版只做全局安装的技能目录（`~/.aliasagent/skills/` 下，与 config/spill 同根），不做工作区一级的技能，也不给 `read_file` 开工作区边界例外。技能目录以动态段拼进系统提示词（先例：`lib/services/compaction/guard_anchors` 的每轮注入）。
- **已定（2026-11-06 用户两轮拍板）**：技能与斜杠命令拆两个 change、技能先行；`load_skill` 带文件参数，允许读同一技能目录内的附属文件（只允许解析后仍在技能目录内的相对路径）；「安装」= 目录约定（文件放进 `~/.aliasagent/skills/` 即生效），**不新增任何交互界面**；技能对所有 Agent 模板全量生效、无逐模板开关（子 agent 共用装配路径自动继承）；斜杠命令后置单独立项，届时只做提示展开型（含 `/技能名` 显式触发），本地动作型与输入补全弹菜单不在首版。技能格式按开放规范 Agent Skills（agentskills.io）实现，事实源已抓进 `Docs/AgentSkillsDoc.md`（含字段硬限 64/1024/500 与 Claude Code 扩展字段的划界）。
- **落地（2026-11-08 ~ 11-10）**：`add-skill-mechanism`（已归档）→ `refresh-skill-catalog-each-turn`（热刷新，已归档）→ `add-slash-commands`（提示展开型 + `/技能名`，已归档）。用户文档 `Docs/user-guide/skills.md` / `slash-commands.md`。
- **追加立项（2026-11-11 用户拍板，反转 2026-11-06「输入补全弹菜单不在首版」）**：斜杠技能名 Tab 补全，change `slash-command-completion` —— **已实现并归档（2026-11-12，提交 `3e5ec1c`）**。
- **同批已机制化（2026-11-10，change `model-truth-from-gateway` 已归档）**：模型上下文窗口与缺省思考强度以 magpie 网关目录为事实源；首启向导探测门；脏模型名可见；推理强度每轮重解析（改完下一条消息生效）。

### [x] MCP 客户端接入 —— **已完成并归档**：`openspec/changes/archive/2026-11-28-add-mcp-client`（37/37）。主 spec `mcp-client` 新建（带 `## Purpose`），`agent-runtime` / `startup-tool-readiness` / `web-core-shim` / `user-documentation` 四份 delta 已同步，`openspec validate --specs` 67 → 68 passed；用户文档 `Docs/user-guide/mcp.md`，协议事实源 `Docs/MCPDoc.md`。原条目保留作历史。

- 由 AliasAgent 作为客户端发现外部工具并转成现有工具定义；不要求模型服务支持服务端工具，也不是子 agent 的前置。

### 已归档，成员自主注册未通过 · [成员自助注册 MCP](openspec/changes/archive/2026-12-24-add-agent-mcp-registration/tasks.md)

Rust 核心复用同一配置写入路径，提供注册、注销与列表工具以及对应管理 CLI。工具受模板和群工作授权约束，发现后的变化从下一次模型请求起生效。

### [x] 持久群主（2026-12-04 已归档）

[设计与范围](openspec/changes/archive/2026-12-04-persistent-group-owner/proposal.md) · [执行记录](openspec/changes/archive/2026-12-04-persistent-group-owner/tasks.md)。

### [x] 外部成员接入（2026-12-05 已归档）

[设计与范围](openspec/changes/archive/2026-12-05-add-external-harness-agent/proposal.md) · [执行记录](openspec/changes/archive/2026-12-05-add-external-harness-agent/tasks.md)。Gemini 尚未在本机验证。Codex 会话独立存储尚未通过真实用户验收，见统一修复 C1–C4。

### [x] 模板工具库与按职能选配 —— 2026-12-06 开发版验收通过

桌面模板页与管理 CLI 共用职能分组，新建网关与 Codex 模板按执行方式推荐应用工具。[提案与验收范围](openspec/changes/archive/2026-12-06-add-template-tool-library/proposal.md)

### [ ] 模板编辑和建群交互（G1、D1 和 F2 专项核对已通过，统一变更已归档，未整体放行）

[设计与范围](openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/proposal.md) · [执行记录](openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/tasks.md)。

### [x] Agent 友好 CLI（外部 agent 当管家）—— 2026-12-06 完成模板、单聊和群聊验收

- 方向（2026-11-28 用户拍板记录）：暂不做应用内自持管家；给应用全部操作补 agent 友好 CLI，由外部 agent（如 DSH）当管家。形态 = 薄 JSON-RPC 客户端（WebSocket `/ws`），复用无头核心 34 个管理 RPC；generic `call` + `methods`（与 `kCoreRpcMethodNames` 同源），不写逐方法子命令；JSON 进出 + 退出码、长参数走 stdin、端口解析复用 `resolveCorePort`、核心不在报可归因错误（v1 不自动拉起）。
- 关键事实（已核代码）：`agent.send` 响应阻塞到整轮结束、返回 `{status, finalText, error, metering}`，CLI 不需要事件订阅（`--follow` 留后续）；`config.save` 全量替换语义，外部管家必须 get→合并→save。
- 实现见 `add-agent-management-cli`。Windows 的 `scripts/aliasagent.cmd` 可按环境调用核心，独立创建、修改与派生模板，再用同一批模板进入单聊和群聊。[使用指南与两份可运行示例](Docs/user-guide/agent-management-cli.md)

### [ ] 群聊并行反应（事件驱动·无屏障）—— 候选，独立（2026-11-28 explore 定方向，用户拍板）

- 方向：群聊反应链改无屏障独立反应——成员空闲即起跑、并行干活，慢成员（长任务）只占用自己不挡别人。投递 queue（轮初快照，同伴回复下次装配 / catch-up 看到）；收敛 quiescent（无人运行 + 无未反应新消息）；预算闸新不闸旧（耗尽只停新反应，在途跑完，长任务不被自动取消）；react-to-latest（lastReactedSeq，无触发风暴）；显式 cancel 才停在途。曾提的「轮末屏障」作废（会令慢成员挡所有人下一轮）。
- 硬不变量：自动收敛只 drain 在途绝不取消；group.send 永不 busy、每组单吸收式执行器（台账 #27/#28）。
- 执行器改事件驱动（启动空闲成员 → 完成即重规划 → 预算闸新 → quiescent）；每成员轮机制（assembleMemberView / send / group_react）不变。spec delta：SHALL NOT 并行反转、串行可见性 → 跨轮 / catch-up、轮末 trigger / round_cap / all_passed → 最新刺激 / 反应预算 / quiescent、runningMemberId 复数、失败 / 取消口径。
- 待敲定（倾向）：失败隔离 vs 中止整链、强制成员保序与否、共享工作区写锁（读并行写排队）、并发上限默认、每组 parallel 开关（沿用 reactionsEnabled 迁移）。
- 前置均已归档；正是 GUI web 化节留待后续的「并行反应 / 自动编排」。方向与理由见 `Docs/RoadMap.md` 三节；确定要做时单独立项（含 user-guide 与单元 / 集成 / live 测试）。

### [x] 旧聊天工具卡归属修复（2026-11-30 已归档）

[设计与范围](openspec/changes/archive/2026-11-30-fix-history-tool-card-attribution/proposal.md) · [执行记录](openspec/changes/archive/2026-11-30-fix-history-tool-card-attribution/tasks.md)。

### [x] [后台命令与完成通知](openspec/changes/archive/2026-12-19-add-background-command-jobs/tasks.md)

由用户全局控制同步等待时长。长命令转后台，按上下文管理进程、输出与通知。默认值、范围、设置位置和并发写入策略见[设计](openspec/changes/archive/2026-12-19-add-background-command-jobs/design.md)。

### [ ] GUI web 化（路线 C）—— 核心 shim/聊天屏/管理界面已归档，余规模优化/TS 迁移/原生壳

- **2026-11-16 用户拍板**：直接 web 化，原「路线 A（旧界面框架 内立设计系统）先做」取消（原话「既然web化是目标，就没有A的必要吧」）。方向与理由见 `Docs/RoadMap.md` 三节 GUI 改造条。
- 形态：旧核心 业务层抽成无头进程 + WebSocket/JSON-RPC shim，C++ sidecar 仍由该进程 FFI 加载；界面用 web 技术栈重写（Tauri 壳或内嵌浏览器窗口，立项时定）。周级、多 change、逐屏灰度迁移。
- F-002（工具/思考卡片默认折叠单行）、F-003（贴底自动跟随）、F-004（跳到底部按钮）并入新界面需求，不在旧 旧桌面界面修（2026-11-16 用户选定；台账 `Docs/feedback.md`）。
- **第一块基石已归档**：change `web-ui-core-shim`（无头 原核心 + WebSocket/JSON-RPC + 本地静态服务 + 最小 web 验证页）2026-11-21 归档（提交 `fd9f340`），主 spec `web-core-shim` 已同步。
- **后继条目（change `web-ui-core-shim` 任务 5.3 登记，2026-11-18）**：
  - [x] 完整聊天屏 change：把最小验证页扩成完整聊天屏，含 F-002（卡片折叠）、F-003（自动贴底）、F-004（跳底按钮）、会话列表虚拟滚动、消息分页落地（RPC 读路径的 `message.query` 游标分页已存在，屏上要真正用起来）。**另须修两个已确认缺陷（2026-11-21 用户拍板并入本 change）**：① 工具轮空正文助手消息渲染成空气泡、真回复被淹没（`web/src/App.tsx`，见 `Docs/known-bugs.md`「web 验证页」条）——空正文工具轮不渲染独立空气泡、toolCalls/thinking 折叠成卡、live 与 history 一致；② WS 断开无自动重连（`web/src/protocol.ts` onclose 只置状态）——加自动重连+心跳保活。**已完成**：change `web-chat-screen` 2026-11-22 归档（提交 `2f57b43`），两缺陷均修，主 spec `web-chat-screen` 已同步。
  - [x] 管理界面 change（2026-11-22 用户拍板三阶段合一）：① 会话管理（新建/删除/重命名/切换模板）③ 图片输入+上下文占用环 ② provider/模板管理+首启向导；含核心接线（配置进程内同步/空配置启动门/AgentSessionController）。**已完成**：change `web-management-ui` 2026-11-22 归档，22/22 任务、双变异红证据、11 屏视觉验收、live 探测写回核验；主 spec `web-management-ui` 新建 + `agent-template-management`（删除开放）/`web-core-shim`（空配置启动）MODIFIED 同步。
  - [x] 群聊 change `agent-group-chat`（2026-11-22 用户拍板立项）：组内 agent 共享对话记录作公开上下文，各成员工具调用/思考仅自己与用户可见。口径（explore 敲定）：单一原文 + author/visibility 两列；视图 = 可见性过滤 + 主客体映射（自己→assistant 第一人称，他人→user 轮「X 说」，Anthropic 兼容端点无 name 字段已核文档）；**逐成员视图为压缩对象**（主客体一致 + 阈值逐成员窗口天然满足钉死规则 + 摘要泄漏通道结构消失）；调度 v1 用户点名；公开回复自包含纪律；成员 = 模板 + 会话级覆盖层（新能力 agent-instance-overrides：工具子集/提示词追加/effort）；web 组视图（公开时间线 + 成员私有分栏 + 逐成员真实上下文/占用环）。规模优化并入本 change 前置。**已完成**：2026-11-22 归档，66/66 任务 + 主循环 §11 复核（全量 +1039 ~1、四变异独立红证据、真核心组视图视觉验收 design_audit 0/86、live 真模型隐私隔离）；主 spec `agent-group-chat` + `agent-instance-overrides` 新建，`context-compaction`/`session-persistence`/`web-core-shim` MODIFIED/ADDED 同步。自动编排（@mention 解析/主持人/并行发言）留待后续 change。
  - [x] 群聊自发反应 change `group-reactive-mode`（2026-11-22 立项，2026-11-23 归档）：统一群聊行为 + 每组「自发反应开关」默认开（旧组迁移回填 false）。所有公开消息触发反应轮；**用户发送永不拒绝**（吸收式长驻执行器内部串行，每条用户触发一份 cap 预算，台账#28）；**结构化 PASS**（group_react 工具 {pass,message}，pass=true 吞元话术，代码读标记不靠文本哨兵，台账#29）+ **缺调用纠正重试**（最多 2 次类比工具失败，超限才 failed）；**默认沉默提示词**（few-shot + 相关性门槛，live 沉默率 80%/57%、all_passed 自然收敛）；每组轮数上限可配置（界面输入框，默认 8 范围 1..50）；@mention 定向必应；schema v11。**已完成**：34/34 任务 + 主循环 §8 复核（全量 +1171 ~2、七变异独立红证据、live 真模型 @乙 重试后 replied + 元话术不泄漏、视觉验收）；三份 delta（agent-group-chat/session-persistence/web-core-shim）MODIFIED/ADDED 同步。并行反应/token 预算治理留后续。
  - [x] 群聊成员身份与口吻 change `group-member-identity`（2026-11-23 用户实测推动，当日归档）：六处提示词定制——① 身份锚第一人称视角（「你就是丙本人，别人叫你丙，你自己发言用我」，删旧「唯一称呼」外部标签 framing）② 群成员名单每轮现读注入 ③ 不替别人发言（禁冒充编造抢答，允许引用回应实际说过的话）④ 名点识别（叫你回应、叫别人除非实质补充否则 PASS）⑤ 禁自我署名（系统自动按 author 标名）⑥ 评价对象未出现→pass=true 等待不编造（不凭空造对象/不假装读不存在的文件，优先于名点识别）。**已完成**：15/15 任务 + 主循环复核（全量 +1177 ~2、live 真模型丙先讲甲乙评真笑话无假文件、第一人称无自我署名、视觉验收）；agent-group-chat delta 同步。自动编排（理解任务先后依赖、按依赖序触发）留后续 change。
  - [x] 群聊界面微信化 change `group-chat-layout`（2026-11-23 立项，2026-11-24 归档）：会话列表抬到应用层常驻（群/单聊混排）+ 群聊作为普通会话只换主区 + 成员名单右置 + `[群聊 | 成员视图]` 双标签（成员视图独立：选择器+私有行+真实上下文+占用环）+ 窄屏成员抽屉 + 删除底部私有分栏。返工 R.1~R.17：单聊加载错误出口 / 群加载代次入口 / 重载保留已加载内容 / 抽屉跨断点 / main 地标 / 成员按钮只在群聊标签 / 换群不重放旧链提示 / 滚动存档 / 删除关面板 / 测试质量 / 群上下文跨核心重启存活（`ensureGroupContext` 按需重注册；自定义工作区不持久化、重启回落缺省为已知限制）/ `group.chain` 失败可归因（error 字段 + `group-chain-error`）。**已完成**：43/43 + 主循环复核（web 115+20+39、旧界面框架 1192、变异独立红、真核心老群重启后反应正常、隔离核心 reactions 脚本 exit 0 + 成员视图视觉验收）；提交 `0132c5f`；agent-group-chat / web-chat-screen delta 同步。
  - [x] 群聊观感精修 change `chat-bubbles-avatars`（2026-11-24 用户确认 SVG 样式稿立项，当日归档）：① 头像（模板 + 用户，默认 GitHub 式 identicon 哈希 5×5 对称图案 + 可选上传覆盖）② 聊天气泡（用户靠右 / 成员靠左带头像名字，单聊群聊一致）③ 右侧成员卡片重设计（头像 + 工作状态徽标 + 占用环只画环悬停看详情 + 齿轮 ⚙ 收纳，隐藏工具长列表）。**已完成**：41/41 + 主循环复核（web 137+24+40、旧界面框架 1222、identicon 变异独立红、四图视觉验收、design_audit）；提交 `5750c83`；6 份 delta（agent-config/agent-template-management/agent-group-chat/web-chat-screen/web-management-ui/context-occupancy-ring）同步。
  - [x] Windows 桌面壳 change `windows-desktop-shell`（2026-11-24 用户拍板方向 B 立项，2026-11-25 归档）：WebView2 独立窗口 + 系统托盘后台运行（关窗隐藏到托盘、托盘菜单「打开窗口/退出」、双击重开、退出停核心子进程）+ 固定端口（`core.port` / `--port` 覆盖，壳拒绝 `--port 0`）+ 核心子进程管理（就绪探测 / 崩溃可归因 / 仅显式重启）+ 单实例（第二次双击唤起已有窗口）+ `--selftest` 无窗口自检。解决「每次开界面都要助手手动开网页」痛点。**已完成**：43/43 任务（含 6.1a–e 五条返工）；归档于 `openspec/changes/archive/2026-11-25-windows-desktop-shell`；主 spec `desktop-shell` 新建（带 `## Purpose`），`web-core-shim`（MODIFIED+ADDED）与 `desktop-build`（ADDED）已同步，`openspec validate --specs` 66 → 67 passed。壳选型 C# WinForms+WebView2+NotifyIcon（net10.0-windows，自包含发布 `scripts/build_desktop_shell.ps1`）；是路线 C 轻量原生壳（Tauri 正式壳留后续）。
  - [x] 输入区/侧栏小 UI 精修 + 程序图标 change `gui-polish-batch`（2026-11-25 / 2026-11-26 攒批立项，2026-11-29 归档）：① 单聊模板选择器从会话侧栏页脚挪到单聊输入区（label + `h-7` 小下拉，与群聊「发言人」下拉同形态），侧栏页脚只剩全局设置菜单 + 用户头像块，切换失败「阶段 + 候选名」提示跟着进输入区；② 品牌程序图标 = `identicon('Alias Agent')`（哈希 `0x4411BCF6`、colorIndex 0、网格 `.###./.###./##.##/.###./##.##`、深色底 `#0F172A`），零依赖生成脚本产出 SVG + 16/32/48/256 PNG + 32bpp BMP 帧 ICO，壳 exe `ApplicationIcon` / 窗口 / 托盘、旧界面框架 `app_icon.ico`、web favicon 全部换成产品图案。**已完成**：27/27 任务；归档于 `openspec/changes/archive/2026-11-29-gui-polish-batch`；四份 delta 已同步（`web-chat-screen` ADDED×2 + MODIFIED、`web-management-ui` MODIFIED、`agent-group-chat` ADDED、`desktop-shell` ADDED），`openspec validate --specs` 68 → 68 passed。
  - [x] 全局设置菜单 change `global-settings-menu`（2026-11-25 立项，2026-11-28 归档）：把 web 管理入口收归**左栏底部唯一入口**——「设置」按钮点击在按钮上方浮出圆角菜单，**恰好两项**「Provider 配置 / 模板配置」，复用既有 `ProvidersPage` / `TemplatesPage` 与 `App.panel`，不新建管理屏、不加第三项；**BREAKING（界面入口变更）**撤掉单聊头部 `open-providers` / `open-templates` 两个按钮（单一入口），群视图与空选中都可达（修复群视图无管理入口）。**已完成**：15/15 任务（含群聊 e2e 新增用例、4 处旧入口改走新 helper、两份文档守卫锚点换新口径）；归档于 `openspec/changes/archive/2026-11-28-global-settings-menu`；主 spec `web-management-ui`（ADDED「全局设置菜单（左栏底部唯一管理入口）」+ MODIFIED「管理屏视觉验收」）与 `web-chat-screen`（ADDED「单聊头部不承载管理入口」）delta 已同步，`openspec validate --specs` 67 → 67 passed。
  - [x] 工作路径 change `custom-workspace`（2026-11-27 立项，2026-11-28 归档）：工作路径变成单聊 / 群可见可切——`sessions.workspace`（schema v11→v12，只 `ADD COLUMN`、不回填）+ `session.create` 可选 `workspace` + `session.setWorkspace` / `group.setWorkspace` / `workspace.listDirs` + 每轮系统提示词注入当前工作区（切换下一轮生效）+ 群切换传播到全部在册成员实例（成员轮开始对齐）+ web 单聊头部标题旁与群视图右栏顶部「群工作路径」栏；配套修 `SidecarBridge.ensureContext` 设置工作区失败被静默吞掉（不留 allow-all 空工作区上下文）。返工 12.1~12.13：12.1~12.9 把「手输路径」改成应用内文件夹选择对话框（目录由核心 `workspace.listDirs` 提供，浏览器拿不到本机绝对路径）；12.10 框被 30+ 子目录撑到满屏 → 70dvh；12.11 加「此电脑」虚拟根 `@drives` 支持跨盘；12.12 框高由 max-height 改固定高度（换目录不跳变）；12.13 按用户明令加回可编辑路径地址栏并与显示文件夹双向同步。**已完成**：47/47 任务（含真模型 live 注入 / 切换与两张截图视觉验收）；归档于 `openspec/changes/archive/2026-11-28-custom-workspace`；6 份 delta（`session-persistence` / `web-core-shim` / `agent-group-chat` / `agent-runtime` / `web-chat-screen` / `user-documentation`）已同步，`openspec validate --specs` 67 → 67 passed。
  - [ ] 规模优化（`agent-group-chat` 前置已落地一部分：成员视图按需装配 + 解析缓存随驻留视图淘汰）：单会话 `Agent.restore` / `_history` 发送/创建路径仍全量载入历史并常驻属现状，待后续定边界。
  - [ ] 核心 旧核心→TS 迁移 change（终态 C++ + TS）：原核心是过渡层，架构验证通过后迁移；C++ sidecar 恒留。

### 明确不做（见 `Docs/rejected-approaches.md` 第 24、25 条）

快照回退、命令审批/沙箱、向量检索 —— 已由用户否掉，不再提。


---

### [x] 上下文压缩：L1 摘要泄漏 `ASSISTANT` 角色标签 —— **已修（2026-10-25 核实）**；后半（重复对话下 L1 冗余）已拆成单独条目

> **2026-10-25 核实记录**：清洗函数已经落地 —— `lib/services/compaction/model_summary_provider` 的 `stripLeadingRoleLabel(String)`，在两个返回值处都调用了（文件内两处 `stripLeadingRoleLabel(...)` 调用点）。
> **但没有任何用例守着它**：全 `test/` 搜 `stripLeadingRoleLabel` 命中 0；`test/unit/model_summary_provider_test` 跑 `+10 All tests passed!` 也不覆盖这条。所以「改坏了不会红」—— 补用例另立一条（见本文件末尾）。

**性质**：真缺陷（角色标签泄漏）＋ 设计商榷（冗余收拢）。

**背景 / 证据**：live 测试 `compact_quality_live_test` 的输出
`live_real_context_output.txt`（摘要 dump）里，第 2 条 L1 摘要正文以 `ASSISTANT用户在多轮开发中…` 开头
（第 1 条却是正常开头的 `对话摘要：…`）。这条污染的摘要会**原样进入真正发给 AI 的上下文**。

**2026-09-13 复现 + 新证据（比上次更严重）**：重跑同一用例（`All tests passed!`，27s，摘要 610 / 626 tokens），
**两条 L1 都带上了角色标签**，且形态不同：
- L1 覆盖 `[1,133]`：`ASSISTANT: 用户目标：重构项目配置，关键改动是把连接超时从 120 秒改为 30 秒。…`
- L1 覆盖 `[134,270]`：`ASSISTANT用户在多轮开发协作中，围绕一个 原开发工具链 项目…`
**现场文档**：`Docs/context-history-sample.md`（模型实际看到的上下文，顺序 L2 → L1 → 原文；
用 `extract-summary-history` skill 生成）。**上一轮只有 1/2 命中，这次 2/2 —— 不是偶发。**

**根因（已核实代码）**：
- `lib/services/compaction/model_summary_provider:176-183` 的 `_messageText` 把对话转写成
  `${m.role.toUpperCase()}: ${m.content}`（即 `USER: …` / `ASSISTANT: …`）。
- 摘要模型总结某段时，把转录里的 `ASSISTANT:` 标签**原样复制进了它自己写的摘要**。
- 代码对 `summarize` / `summarizeText` 返回的文本**没有“剥离前导 USER/ASSISTANT/SYSTEM 角色标签”的兜底**
  （已有：空摘要兜底 `R1-5`、失败兜底——唯独缺“正文误带角色标签”的清洗）。
- 该 L1 摘要落盘为 `ClosedSummary`（progressive closure）后会被**复用缓存**再吐出，
  脏标签会跟着持续出现。

**次要（设计商榷）**：
- `lib/services/compaction/compaction_plan` 对高度重复对话按“原始 token 累加 > T”切成多个 L1 批，
  每批独立成摘要 → 多条内容重叠的 L1 摘要（本 case 为 2 条：`[1,133]` 628 tokens / `[134,270]` 548 tokens）。
- L2“摘要之摘要”（`l2GroupCount`，超预算才收拢）本次未触发，因为 L1 投影已放得下，
  于是两条重叠摘要都被放进上下文。
- 商榷点：对“重复对话”是否应让 L2 更早收拢以压低上下文里的重复？属调优/取舍，需评估。

**⚠️ 动手前必读**：本条的「期望方向 2」以及一切 L2 触发条件的调整，**必须先对照本文件顶部「🔒 钉死的原始要求」的自检五问** —— **不得靠"至少 N 条才合并"这类条数门槛让它更早触发**（那正是用户禁止的偏离方式，且代码里已经存在一处）。

**期望方向（供后续 change 参考）**：
1. 给摘要结果加“剥离前导角色标签”的清洗（USER/ASSISTANT/SYSTEM 前缀），入口在
   `model_summary_provider` 的返回值处或投影构建处。
2. 评估：高度重复对话下，是否让 L2 收拢更早触发，减少上下文冗余。

**来源文件**：`lib/services/compaction/model_summary_provider`、
`lib/services/compaction/compaction_plan`、`live_real_context_output.txt`。

---

### [ ] 删除 SearXNG + `web_search` 改为「仅付费有效 + 失败返回空结果」

**性质**：清理死代码 + 优雅降级（非新功能）。两件是一体：删除的前提是“搜索失效变优雅”。

**背景 / 证据（已核实代码）**：
- `sidecar/src/search_provider.cpp:137-142`：`ensure_search_infra` **跳过 SearXNG 健康检查**，直接 `set_available(false)`（注释“assume unavailable”）；`searxng_search.cpp:36-40` 的 `is_configured()` 据此返回 false。故 `get_configured_providers()` **从不返回 SearXNG**。
- 结论：当前运行时搜索**本来就是“付费-only”**（还剩 zhipu / kimi，均需 API key）。删除 SearXNG ≈ **清死代码，功能零损失**。
- 现状 `dispatch_web_search` 在无可用 provider 时返回 `error_json("No search providers configured")`（`search_provider.cpp:265-266`）——即“搜不了会报错”。

**期望方向**：
1. 删除 SearXNG provider（`sidecar/src/searxng_search.cpp/.h`、`scripts/setup_searxng.sh|.bat`、`scripts/start_searxng.bat`、`tools/searxng/`）——纯清理，不依赖、不误伤。
2. `web_search` 改为“仅付费生效 + 软失败”：无可用 provider / 全部失败 / 结果为空 → 返回 `{ok:true, results:[]}`（空结果），而非报错，让 AI 看到“0 条”自然知道搜不了。入口在 `dispatch_web_search`。

**说明**：本项与“免费搜索 / 浏览器”无关；且删除 SearXNG 后**并不会自动出现免费搜索**——免费搜索的另议（见下条）。

**来源文件**：`sidecar/src/search_provider.cpp`、`sidecar/src/searxng_search.cpp/.h`、`scripts/setup_searxng.*`、`scripts/start_searxng.bat`。

---

### [x] 添加「独立浏览器工具」，已定路线甲（外置窗口）——**已立项、已实现、已归档**：`openspec/changes/archive/2026-09-13-add-browser-tool`

**⚠️ round-10 更正（12.26(15)）**：本条原先写「仍未实现，需先 spike」「尚处 PARTIAL / 需 spike」「下一步：先跑聚焦验证…再开 change 立项」——**均已过期**。该 change 已立项并落地、现已归档（`openspec/changes/archive/2026-09-13-add-browser-tool/`，含 `.openspec.yaml` + proposal/design/specs/tasks；`scripts/browser_worker.py`、`sidecar/src/browser.cpp` 均已实现）。**12.34 在归档前已勾**（2026-10-25 核：该 tasks.md 里 `- [x] 12.34`）；**12.1 已按用户裁定结案（口径是「未复现」，不是「已修复」）**；12.30 / 12.33 已完成。剩下的只有 **live 真实桌面验证**这一条活的待办，见下面「add-browser-tool live 真实桌面验证未通过」。（**⚠️ 更正历史：round-12 / round-13 写的「12.1 与 12.30」、以及「剩余未完成项只有 12.34」都已过期 —— 以归档 tasks.md 的 checklist 为准。**）

**决策**：选 **外置浏览器窗口**（路线甲），非内嵌。内嵌（WebView2）是**另一条独立替代路线**，暂缓，不是“增强”。（2026-11-28 更新：内嵌化方向已定——headless + 应用内按需面板，非 WebView2 路线，见下方「浏览器工具 headless 化 + 按需小窗」条；本条原决策保留作历史。）

**性质**：新功能。**定位精确**：一个**独立于 `web_search` 的 sidecar 工具**，agent 可自由用于“搜索 / 导航 / 填表 / 看 JS 页 / 别的事”；**不是**把浏览器塞进 `web_search` 当免费搜索替代（此前 C1/C3 反证的是那个错误表述，不构成否决）。**已被 `add-browser-tool` 实现**（见上）。

**机制（方向已定）**：
- **接入层**：**sidecar 工具**，镜像 `web_fetch` 的 Python 子进程模式；**不是 harness 级 MCP**——DeepSeek 端点不支持 MCP/server 工具（`Docs/DeepSeekAPIDoc.md:100,697`）。
- **驱动**：**Playwright 驱动系统自带 Edge/Chromium**（`channel="msedge"`/`chrome`，**免 ~150MB Chromium 下载**），**headed（用户可见）**，一次任务一个持久会话。
- **输出**：每步把页面落成 **DOM / 内文文本快照**，喂 DeepSeek。~~**OCR 仅在纯图页面才兜底**~~ —— **⚠️ round-11 更正（12.29）：OCR 已由 `design.md:24` 明确列为 Non-Goal（本 change 不做 OCR）**，此处原写法与之一致性不足，以 design 为准。
- 绝不与 `web_search` 混；`web_search` 独立保留（付费-only + 失败空结果，见上一条待办）。

**已确认的关键性质（这几轮问答定下）**：
**⚠️ round-11 更正（12.29）：下面第 82-90 行原写「外部未验证、待 spike 回填」「必须先验证」等 —— 这些实测**已经做完**（`openspec/changes/archive/2026-09-13-add-browser-tool/tasks.md` 的 1.1–1.6 均已回填结论：多轮循环支持深多步、headed 资源与最小化/遮挡行为已实测、channel 已定、单 tab/弹窗/下载已实测、遮挡与权限抑制已实测）。以下段落保留为**立项前的原始计划**，其「未验证」措辞**已过期**，不要再按它判断现状。**
- **AI 走程序级控制**（Playwright/CDP 命令直达浏览器进程，非屏幕级模拟）。~~窗口最小化/被遮挡是否影响 AI 操作……外部未验证行为，需实测（对应 change 的 task 1.2）后回填~~ —— **已实测回填（task 1.2/1.5）**。
- **默认藏在后台、不频繁弹窗**：不每步调 `bringToFront`；**跟进点击新开的标签页**（design 甲——原「单 tab 复用」的写法已作废，多标签页为预期）；**自动处理** `alert`/`confirm` 对话框；避免触发下载 / 权限弹窗——“不弹窗/无下载/无权限/新页可被跟随是否真能保持”为**外部未验证**，需实测（task 1.4）回填。把窗口提到前台仅通过显式可见请求，该机制**不在本 change 范围**（另行立项）。
- **健壮性（公共验收标准，须写进实现）**：看门狗**检测关窗→可检测失败→AI 重开会话**；**每步重读实时快照**（不信任上次）；URL / 内容**分叉检测**；**用户接管信号**（检测到用户手动导航/切页 → 知会 AI 重读）。

**风险 / 门槛（立项前的判断，现状见上）**：
- ~~**多轮 tool_use 循环是否已就位**——**硬前提**，必须先验证~~ —— **已验证（task 1.1：支持深多步）**。
- **headed 资源成本**：约 300-500MB/tab、2-5s 冷启动、孤儿进程风险（归档 `openspec/changes/archive/2026-07-27-upgrade-web-fetch-crawl4ai/design.md`）；**已实测回填（task 1.2）**。
- ~~**需 spike（外部事实，未验证）**：最小化/隐藏窗口是否会被某些动作重新拉回前台~~ —— **已实测回填（task 1.2）**。

**下一步**：**已不需要「先立项」**（change 已立项、落地并归档到 `openspec/changes/archive/2026-09-13-add-browser-tool/`）。该 change 的 tasks.md 里 **12.34 也已勾**（2026-10-25 核）—— 现在**没有**任何未完成条目留在那份 tasks.md 里。剩下的是**活的待办**：`add-browser-tool live 真实桌面验证未通过（白屏卡死 + browser_available probe 超时）`，见本文件后面那一节。

**来源文件**：`sidecar/src/web_fetch.cpp`、`scripts/fetch_worker.py`、`Docs/DeepSeekAPIDoc.md`、`openspec/changes/archive/2026-07-27-upgrade-web-fetch-crawl4ai/design.md`。

---

### [ ] add-browser-tool live 真实桌面验证未通过（白屏卡死 + browser_available probe 超时）

**性质**：真实缺陷（浏览器工具在真实桌面的端到端可靠性未确认）＋ 待查。**5.3 暂不视为验收通过**。

**背景 / 证据（2026-09-06~07 实跑多次）**：
- 一次运行旧版浏览器集成测试 返回 `exit 0 / All tests passed`（脚本断言层未抛错：模型真实调用 browser_navigate/browser_snapshot，sidecar.log `browser-record` 符合 raise_count=0/tabs=1/snapshot_len=29）。**但用户目击真窗口白屏、卡死**，据此不能判“通过”。
- 另一次运行 **skipped**：`browser stack unavailable: {ok:true, available:false, error: browser probe did not run}`（`browser_available()` 的一次性 subprocess probe 30s 超时）。
- 手动跑 probe（`python scripts/browser_worker.py` 发 `{"cmd":"available"}`）仅 ~1.5s 即返回 `available:true, channel=msedge`——worker 探测本身不慢，是 C++ `subprocess::run` 包装在真实桌面负载下超时。
- 曾怀疑残留 `msedgewebview2.exe` 泄漏，**经查父进程为 SearchHost.exe / WidgetBoard.exe（Windows 系统组件），非本工具 worker**，排除该假设（此前误杀一批系统组件子进程，已向用户说明）。

**根因（未定，待排查）**：
- 白屏卡死：可能 headed Edge worker 在真实桌面的资源/渲染不稳、或 `lib/main` 的 `_initSearchAndTools` 异步化（await browserAvailable）影响启动、或 integration_test `-d windows` 真窗口渲染。
- probe 超时：`browser_available()` 一次性 subprocess probe（spawn python → headless 探测 Edge）在系统负载下不稳（30s 超时）。
- headed Edge worker 进程清理：此前发现该环境下 `in_job=false`（宿主已在 job 内 → AssignProcessToJobObject 失败 → TerminateJobObject 无效）→ 孤儿 Edge 进程风险。

**期望方向（后续 change/修复）**：
1. 系统排查白屏卡死 + probe 超时确切根因（app 启动日志 / sidecar.log / probe 确切报错栈）。
2. 修 `browser_available()` probe 稳定性（降一次性 headless Edge 冷启动成本 / 更长超时 / 重试 / 缓存结果；**不可**复用持久 worker——探针在 app init 阶段跑（`_initSearchAndTools`@main:518），此时没有任何浏览器会话，持久 worker 是每次 browser 任务才懒启动，无可复用对象）；确保 headed Edge worker 退出时可靠清理，规避孤儿进程累积。
3. live 真实桌面可用性需重新验证；在此之前 5.3 不视为通过。

**来源**：`integration_test/browser_live_test`、`sidecar/src/browser.cpp`（browser_available subprocess probe、run_browser_op 进程管理）、`lib/main`（_initSearchAndTools 异步化）。

---

### [x] 无头浏览器与按需小窗（2026-11-30 已归档）

[设计与范围](openspec/changes/archive/2026-11-30-browser-headless-panel/proposal.md) · [执行记录](openspec/changes/archive/2026-11-30-browser-headless-panel/tasks.md)。

### [ ] 退役 旧桌面窗口（live 测试迁无头核心 + 删 旧桌面 UI 层）—— 候选，独立（2026-11-29 用户拍板「之后应该要退役旧界面框架窗口」）

- **关键事实（已核代码）**：旧桌面窗口**已不是产品**——产品核心由 Rust 宿主和业务进程组成（C# 壳 `CoreLauncher.cs` 拉起），GUI 是 web，壳是 C# WinForms+WebView2，整条产品链路不经过 旧界面框架 exe / windows runner。旧桌面窗口（`lib/ui/`、`lib/main` 的 `MyApp`/`ChatScreen`、`windows/` runner）现在**只靠 live 测试吊着**：`integration_test/` 下约 25 个用例仍 `pumpWidget(MyApp)` / `-d windows`，且不少自句柄化后已坏（"no current session"，见 `Docs/known-bugs.md`）。
- **两步**：① 把窗口版 live 测试迁到无头核心 harness——`browser-headless-panel` 的 8.1/8.4 是第一个（browser live 改走 `agent.send` + browser-record 通道），立范式后推广到其余 ~25 个；② 迁完删 旧桌面 UI 层（`lib/ui/`、`MyApp`/`ChatScreen`、`windows/` runner、旧界面框架 app 构建）。**核心 旧核心 层（`lib/services/`、`lib/core/`）留着**，那是 web GUI 在用的业务层，到 ④ TS 迁移才动。
- **位置**：`browser-headless-panel` 之后的跟进候选，**独立于 ④ TS 迁移**（旧桌面 UI 现在就是死重，可先退，不必等核心换语言）。等无头核心 live 范式跑通验证了再单独立项 `retire-旧界面框架-window`。方向与理由见 `Docs/RoadMap.md` 三节。
- **注意**：① 将核心和界面断言迁入可重复的 CLI、组件或协议测试。GUI 验收用同根 CLI 操作后实际客户端的只读截图；旧界面框架 场景图和 `browser.screenshot` 视口图注明来源，按其覆盖登记；② 测 旧桌面 UI 本身的用例（image paste click、context ring 渲染、`screenshot_test`）主体随 UI 退役，是删除/换 web 等价物，不是迁移。

### [ ] 给 `stripLeadingRoleLabel` 补一条守卫用例（2026-10-25 从「L1 泄漏 ASSISTANT」条目拆出）

**现状**：修复已落地（`lib/services/compaction/model_summary_provider`），但全 `test/` 搜 `stripLeadingRoleLabel` 命中 **0** —— 改坏了不会有测试变红。

**验收（能失败的判据）**：新增用例断言 `ASSISTANT: 用户目标…` → `用户目标…`、`ASSISTANT本次…` → `本次…`、以及正常开头（无标签）原样返回；把 `stripLeadingRoleLabel` 改成恒返回原文后该条必须红。

**来源**：`lib/services/compaction/model_summary_provider`、原条目「上下文压缩：L1 摘要泄漏 ASSISTANT 角色标签」。

---

### [ ] 本文件禁令的机器守卫候选（2026-11-04 对 CLAUDE.md 的对抗审查登记）

- **背景（可核）**：CLAUDE.md〈文档地图·五、本文件禁令的守卫现状》列出了"没有机器守卫、违反时不会有任何东西变红"的禁令清单（禁开窗及细则、禁预写豁免句、禁写死行号、禁先于改动写"已修复"、代码先有任务、禁改验收标准、禁 STOP 门禁、Git 授权、TODO 单载体）。
- **候选守卫（按成本从低到高）**：① 起窗拦截 hook——`.claude/settings.json` 的命令前置检查，命中 `Start-Process alias_agent`、旧版桌面启动命令、`run.bat`、`run_all.sh` 时要求确认（2026-11-04 用户已三次为开窗动怒，这条最值）；② tasks.md 扫描——禁 `⛔ STOP HERE` 标记与"已修复先于改动"句式（正则可查，落在 `test/unit/openspec_proposal_test` 旁边新用例）；③ 记录文件扫描——`Docs/`、`openspec/` 下出现 `文件:数字` 形态的行号引用即红（CLAUDE 工作记录规范第 1 条的机器化）；④ 第二待办载体扫描——仓库根出现新的 `*TODO*.md` 即红。
- **验收（能失败的判据）**：每条守卫落成可跑测试或 hook，并各做一次"违规样例必红、合规样例绿"的实测（照 CLAUDE 工作记录规范第 3 条附失败输出）。
- **性质**：立项待做；动手时走 `/opsx:propose` 单独立项或并入下一个合适 change。

---

### [ ] 重复对话下 L1 摘要冗余（2026-10-25 从同一条目拆出的「设计商榷」半）

**现象（原条目记录）**：高度重复的对话被按「原始 token 累加 > T」切成多个 L1 批，每批独立成摘要 ⇒ 多条内容重叠的 L1 摘要同时进上下文（该 case 为 2 条：`[1,133]` 628 tokens / `[134,270]` 548 tokens），L2 因投影放得下而未触发。

**⚠️ 动手前必读**：任何让 L2 更早触发的调整都必须先过本文件顶部「🔒 钉死的原始要求」的自检五问；**不得**用「至少 N 条才合并」这类条数门槛（那正是被禁止的偏离方式）。

**验收（能失败的判据）**：待设计。先给一个可核的度量：同一段重复对话下「投影里 L1 摘要的 token 合计」应当下降，且不引入条数门槛。

**来源**：`lib/services/compaction/compaction_plan`、`lib/services/compaction/model_summary_provider`。
