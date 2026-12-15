# Antigravity 外部 Agent 设计

## Context

基线为 `1ce44a1`，范围见 [proposal.md](proposal.md)。用户确认的比较对象是 AliasAgent 的正式 Codex 使用路径。当前能确认本机安装了 Antigravity App 2.39.0，PATH 与 Windows 标准安装位置未发现 agy。本次未安装 CLI、登录或进行 ACP 实测。下列方法是设计目标，具体能力以目标 CLI 握手、真实调用和双端结果为证。

- 现有 [外部执行](../../../rust/core-host/src/native/chat/external.rs) 每次调用 setup 时启动，完成后 close，通过原生 ID 恢复。旧规范的常驻表述与之有差异。进程数按同时执行的成员计算，单次执行内部可有纠正轮。
- Codex 单聊使用自主执行。正式群聊另有只读、无网络、本地工具桥和角色目录检查。参见 [群工作授权](../../../Docs/group-work-authorization.md) 与 [历史验收](../archive/2026-12-14-enforce-group-task-authorization/verification.md)。历史混合群包含受控服务，不能证明真实 ACP 或真实账号可用。
- 旧规范中针对 Codex 的 thread、turn、传输及权限字段仍属 Codex。Antigravity 对齐它们产生的用户行为。旧 Purpose 中“首接只有 Codex”描述初始版本，归档时核对摘要与新要求一致。本次不直接编辑主规范。
- `simplify-session-and-template-creation` 也触及模板编辑器。复用实现时仍在使用的同一选择控件与草稿路径，保留其改动。这里不要求该 change 先完成。自由群聊实验、Android 原生壳和 Rust 迁移阶段不在本次范围。

## Goals / Non-Goals

- 共享调度、授权、投递、事件存储与管理 API。两个协议各自负责进程握手、消息编解码和能力适配。每条用例对照同一输入的正式 Codex 行为，分开记录协议、功能、真实使用结果。
- 不新增独立聊天系统、模板级类型、数据库表、模型网关、桌面 App 自动化、其他供应商或仅为 ACP 提供的新交互。保持旧环境可启动，不要求所有用户安装 agy。

## Decisions

### 1. 执行入口和模型（1.1、1.2、1.4、1.7、1.8）

选用 [Google 官方 ACP 服务](https://antigravity.google/docs/ide/extensions/acp/)。桌面 [agentapi](https://antigravity.google/docs/sidecars/) 公开的发送接口不足以承载完整的工具事件、取消和会话级桥接。单次打印模式没有同等会话协商优势。无需反向访问桌面进程或读取其数据库。

配置解析优先已登记项，再识别内置名称。沿用现有命令路径字段和超时范围。显式路径只运行指定程序，缺省查 PATH 和 `%LOCALAPPDATA%\agy\bin\agy.exe`。列表阶段仅发现文件，区分已引用但当前缺失的目标。实际探测或执行时校验版本、握手与能力，不按固定版本号推定功能。手机配置沿用受信任的主机命令发现与未变更命令规则。按实例、目标和命令绑定探测结果，避免异步回写污染其他条目。

使用账号会话返回的配置选项，先设 model，等更新后使用实际 thought_level 选项 ID，显式值与生效值对账。探测使用独立无提示会话，完成即关，记录是否留下空历史。无可用目录时沿用同源缓存、手输或本地默认值。登录由 CLI 自行完成，优先复用已有有效身份，不能推定 App 已登录等于 CLI 已登录。只报告官方登录入口，不复制认证材料。

### 2. 宿主和会话（1.2–1.5）

```text
management CLI / web --> native worker --> delivery + member tools
                                 |                    ^
                                 v                    |
                        host-owned process            |
                         |              |             |
                   codex app-server   agy acp --> HTTP MCP
```

新增独立宿主操作 `antigravity.acp`。共用进程树归属和有界管道。CodexLifecycle 保持原命令约束。ACP 使用 JSON-RPC 2.0，区分客户端请求、服务端请求、通知和响应，分别关联请求 ID、执行代次和 sessionId。不能把携带 ID 的权限请求误当作 prompt 结果。stderr 仅作脱敏诊断。

| 阶段 | ACP 处理 | 证据 |
|---|---|---|
| 建连 | 工作区作 cwd，initialize 协商 v1、认证、resume/load、系统指令与 HTTP MCP。只声明真实提供的客户端能力 | 可执行文件、版本、PID、能力摘要、失败阶段 |
| 新建与续接 | session/new 或 session/resume 带绝对 cwd、当轮 mcpServers、指令。只有 load 可用则隔离其历史重放直至响应结束 | 新旧 ID、工作区、投递 seq。认证、断线和错误 ID 不按丢失处理 |
| 人格 | 优先协商的 systemPrompt 追加，其次验证过的官方运行器扩展或隔离自定义主 Agent。角色、公告、当前成员覆盖随轮刷新 | 不改工作区和全局用户指令。验证恢复后身份、成员改名和两个角色并行 |
| 执行 | session/prompt 在终态才返回，期间消费 session/update。按工具 ID 合并参数与状态，按首次出现定位文本与活动，桥调用与通知去重 | 最终正文、私有过程、工具状态、真实可用用量。总窗口占用不代替本轮输入输出 |
| 结束 | end_turn 且所需交卷成功后使用既有保存逻辑。取消发 session/cancel，回复悬挂的权限请求为取消，等待原请求收尾；握手中取消或超时只回收自有树 | 单终态、进度、无串轮、进程与监听释放 |

[ACP 会话](https://agentclientprotocol.com/protocol/v1/session-setup) 与 [执行轮](https://agentclientprotocol.com/protocol/v1/prompt-turn) 定义上述时序。使用现有启动和关闭超时，长模型执行不套握手期限。新建时送首轮情境，恢复只送新用户行或可见公开增量，过滤自己与他人私有内容。失败保留水位和已有工具事实，用户下次触发可能重新收到未确认输入。不得因失败自动重复外部副作用。

沿用 sessions、group_members 的 external_thread_id 与 external_last_seq。新 ACP 标识使用带类型、目标来源摘要与原生 ID 的可逆封装，摘要不含密钥；旧无标记值仅供 Codex 使用。切换模板、重建或更换运行器时解除不相容绑定，保留产品历史。单纯换群主保留原生 ID，刷新角色权限。保存用旧绑定和当前实例做并发核对，取消和迟到事件不推进进度。

### 3. 权限与交付（1.5–1.7）

- 单聊保留原生读写、命令、上下文和全部已选应用工具。按既有 Codex 单聊自主执行语义处理 ACP 的可裁决权限请求，匹配本轮和具体选项，只作当次决定，不更改全局授权。不可覆盖的账号限制如实返回。不把单聊权限用于群聊。
- 群聊优先使用 [自定义主 Agent](https://antigravity.google/docs/subagents/) 的显式工具清单和 excludeDefaultComponents，结合隔离的运行器配置，禁止从全局或项目重新引入可绕过授权的原生写入、命令、网络、插件、钩子、委派和其他 MCP。保留授权内操作和允许的调查。统一走当前工作及桥端身份校验。自定义 Agent 对 ACP 主会话的实际限制、独立配置发现方式与登录共存均待验证。仅靠提示词或命令沙箱无法证明隔离。
- 将当轮随机身份绑定到既有回环服务，连接同名 aliasagent 的不同实例。优先使用协商到的 HTTP MCP，可使用官方每会话进程模式获得该能力。参考 [CLI 更新记录](https://antigravity.google/docs/changelog/?tab=cli)。不在用户配置、运行日志和证据中保存桥地址或令牌。重连换令牌，旧连接失效。校验实际初始化、目录交互、调用身份与角色，兼容惰性加载，不要求存在 Codex 的 mcpServerStatus/list 或首屏列出全部工具。交卷以桥端首个有效决定为准，沿用原纠正预算，连接恢复仅在未投递阶段重建。
- 用实际工具目录交集确定模板工具，群工具按模式另行提供。主机继续负责 group_work、group_read、group_send、group_react 和群主 group_route。交付和撤权与应用内部走同一事务。按成员和调用 ID 归并懒加载包装与桥的真实工具活动，不以包装名推断授权。
- 直传附件沿用 Codex 提示。read_image 走已有 MCP 图片结果，generate_image 用已有网关与幂等逻辑。原生图片按可证实的完成事件、可读产物或当前作用域的有效文件引用导入，关联会话与成员，防重复与越权。界面按同一公开规则恢复。原生出图验不到时单列缺口，不用网关结果替代。

### 4. 文件范围与消费者

以下路径均相对仓库根。1.x 为开发任务，含测试代码。表中 “新增” 以外均为修改。预计删除文件 0，数据库迁移 0，无新增运行依赖包、锁文件或配套资源元数据。依赖已有 Rust、Web、桌面壳和移动传输。以实际基线逐项核对，漏项先补设计，保留其他 change 的差异。

| 任务 | 文件 | 用途、调用者与结果 |
|---|---|---|
| 1.1 | rust/core-host/src/native/store/providers.rs | config.save 与 provider.probe 接受新类型，保持命令、超时、改名、远端来源与目录独立 |
| 1.1 | rust/core-host/src/native/store/templates.rs | template.list/save、成员覆盖和 effective 解析真实类型，输出两个目标及建议工具 |
| 1.1 | rust/core-host/src/native/store/sessions.rs | 会话切换和 group.view 展示真实来源与原生历史边界 |
| 1.1 | rust/core-host/src/native/store/members.rs | 成员修改与重建识别跨运行器切换，保留纯换任进度 |
| 1.1 | rust/core-host/src/bin/aliasagent/methods.json | 管理 CLI 方法帮助补参数、返回及示例 |
| 1.2 | rust/core-host/src/main.rs | 宿主注册 ACP 执行模块 |
| 1.2 | rust/core-host/src/execution.rs | worker 私有管道按操作分发，互不混用协议 |
| 1.2 | rust/core-host/src/antigravity_execution.rs（新增） | 宿主持有进程、双向请求、限界读写、打断和回收，复用 codex_execution.rs 已导出的 OwnedJob |
| 1.3 | rust/core-host/src/native/chat.rs | 外部类型共用空闲压缩豁免，保持停止、重发 |
| 1.3 | rust/core-host/src/native/chat/model.rs | 模型加载、工具、委派及正式执行选择正确运行器，避免误入网关 |
| 1.3 | rust/core-host/src/native/chat/external.rs | 共用一次执行、投递与交卷流程，按协议选择连接和事件转换 |
| 1.3 | rust/core-host/src/native/chat/external/delivery.rs | 旧 ID 兼容、ACP 绑定、首轮与恢复水位、迟到写入保护 |
| 1.3 | rust/core-host/src/native/chat/external/app_server.rs | 将 Codex 自有建连和目录核对封装给共用调用层，线协议不变 |
| 1.4 | rust/core-host/src/native/chat/external/acp.rs（新增） | 发现、认证诊断、握手、模型探测与应用、会话和权限响应、取消 |
| 1.5 | rust/core-host/src/native/chat/external/events.rs | 提取共享展示与落库入口，保留 Codex 文本及结果去重 |
| 1.5 | rust/core-host/src/native/chat/external/acp_events.rs（新增） | ACP 通知合并到现有正文、工具、图片、计量与终态 |
| 1.5 | rust/core-host/src/native/chat/model/projection/links.rs | 外部图片和工作区引用按会话来源解析 |
| 1.5 | rust/core-host/src/native/tools/picture.rs | 生图网关候选排除所有外部执行目标 |
| 1.6 | rust/core-host/src/native/chat/external/bridge.rs | 两协议共用每轮工具目录、身份、活动关联、图片和交卷 |
| 1.6 | rust/core-host/src/native/chat/external/acp_group.rs（新增） | 群模式配置隔离、工具可达性与重连，工作板仍由现有 work.rs 管理 |
| 1.6 | rust/core-host/src/native/chat/model/group_prompts.rs | 群提示使用当前能力和角色，移除错误的 Codex 身份指引 |
| 1.7 | web/src/protocol.ts | 前端接收新类型、本地标志、模型及档位 |
| 1.7 | web/src/manage/logic.ts | Provider 草稿、探测回填和整表保存保留新旧类型 |
| 1.7 | web/src/components/ProvidersPage.tsx | 双端类型切换、命令、超时与诊断 |
| 1.7 | web/src/components/ImageModelPicker.tsx | 双端生图选择仅显示实际网关 |
| 1.7 | web/src/components/Wizard.tsx | 首启独立发现并创建本地默认模板 |
| 1.7 | web/src/components/TemplatesPage.tsx | 模型默认、手填、档位与派生往返 |
| 1.7 | web/src/components/TemplateToolLibrary.tsx | 区分原生能力和模板勾选工具 |
| 1.7 | web/src/group/model.ts | 群卡片与成员详情识别真实执行器 |
| 1.8 | README.md | 入口索引补足可选依赖与能力 |
| 1.8 | Docs/user-guide/external-harness-agent.md | 两种运行器配置、权限、恢复与影响 |
| 1.8 | Docs/user-guide/configuration.md | 更新字段、发现顺序、超时与示例 |
| 1.8 | Docs/user-guide/provider-models.md | 区分模型来源、缓存与手填 |
| 1.8 | Docs/user-guide/agent-templates.md | 工具、人格和本地默认值说明 |
| 1.8 | Docs/user-guide/web-management.md | 双端创建和编辑说明 |
| 1.8 | Docs/user-guide/group-chat.md | 群角色、工作授权与工具可见性 |
| 1.8 | Docs/user-guide/agent-management-cli.md | 同根发现、配置与试跑命令 |
| 1.9 | rust/core-host/src/antigravity_execution_tests.rs（新增） | 宿主测试，双向请求、断流、取消及清理 |
| 1.9 | test/integration/antigravity_acp_fixture.ps1（新增） | 受控 stdio 对端，确定性产生协议及工具故障，不随产品发布 |
| 1.9 | rust/core-host/src/native/store/tests.rs | 配置、旧数据、远程命令与目标目录回归 |
| 1.9 | rust/core-host/src/native/chat/external/acp_tests.rs（新增） | 执行、恢复、并发、授权与图片协议测试 |
| 1.10 | web/src/manage/logic.test.ts | 三类目标兼容与表单往返 |
| 1.10 | web/src/components/TemplatesPage.test.tsx | 工具、手填与异步目录 |
| 1.10 | web/src/components/Antigravity.test.tsx（新增） | 首启和 Provider 页宽窄屏组件 |
| 1.10 | web/src/components/ImageModelPicker.test.tsx | 排除外部执行目标 |
| 1.10 | web/src/group/model.test.ts | 成员类型、私有活动和占位 |

### 5. 输入、产物、外部动作与恢复边界

下文 R 为当前仓库，D 为 `core.ping` 确认的数据根，W 为会话选定工作区，V 为 `E:\AliasAgentChecks\add-antigravity-external-agent\<build>-<run>`。每组验证一份独立 V，运行前记实际绝对路径和归属。任务临时目录、TMP、TEMP、TMPDIR、下载、解压、构建工具缓存及诊断均安排在非 C 盘。下列为未来 Apply 的范围，非本次已执行操作。

| 阶段 | 输入、入口与写入 | 消费者、边界及副作用 |
|---|---|---|
| 规划与 1.x | OpenSpec 读主规范与现有实现，本次仅创建 change 下 .openspec.yaml、proposal.md、design.md、proposal.md 列出的 9 份规格及 tasks.md。开发逐项对照上表，差异审查只读 | 不改主规范、运行配置、账号或历史。每项在 tasks.md 追加实际文件、结果、拦截检查和凭证，修订记录追加原因 |
| 配置与探测 | config.get、template.list 读 D/config.json 和程序位置；config.save、template.save、provider.probe 在确需保存时经一个同目录 config.json.<id>.tmp 原子替换，失败清理该临时文件。目录可触发官方账号联网查询 | 本地发现不注册 Provider，探测不发送提示。CLI 可创建账号侧空会话或日志，不能承诺绝对无痕；保留原配置和用户已有条目 |
| 正常运行 | agent.send、group.send 读 D/config.json、D/aliasagent.db、W 中适用的指令与工具输入。更新该库及 SQLite WAL/SHM、D/logs/、D/attachments/、D/generated-images/、D/spill/ 中实际生成的记录。每个并发执行在 D/external/<安全实例键>/ 下最多一个专属运行目录，按需一份非秘密角色描述和一个 ACP 日志，退出清理临时角色文件 | CLI 维护账号与原生历史，默认用户目录下 .gemini/antigravity-cli/ 和 .gemini/config/ 由官方工具管理，禁改全局指令、登录材料或桌面数据库。每次实际调用可消耗额度、触发 MCP 或修改 W，用户任务产物数量按工具实际执行；图片按真实生成项去重，持久记录供历史及双端读取 |
| 失败和取消 | agent.cancel、群停止、删除及退出释放当轮绑定、管道和自有进程，清理当轮临时文件。保留已记录私有活动、失败阶段、退出码和未确认水位 | 不删除既有原生会话、不回滚已完成的文件修改、网络调用和费用。未知生图结果不重投。运行日志和证据移除提示正文中的隐私、密钥及桥身份 |
| 2.1 构建 | `./run.bat -BuildOnly` 读源码、锁文件、tools/rg.exe 与已有工具链。允许按缺项获取锁定依赖，进程级 CARGO_HOME、npm_config_cache、DOTNET_CLI_HOME、NUGET_PACKAGES、工具临时目录指向 V 子目录，先核对工具自身缓存位置 | 重建 R/rust/core-host/target、web/node_modules（缺依赖时）、web/dist、sidecar/build/windows、build/dev-native/<版本>/、current.txt、shell 下 bin/obj 与 shell/dist。供组件和壳使用，保留原版本指针和已有产物，不打发布包、不部署。无权下载的工具或共享环境变化另行协调 |
| 2.2–2.4 组件和协议 | `cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1`、`npm --prefix web test` 按缺口过滤；读已编译模块、测试输入与夹具，测试根和临时输出在 V，受控子进程只连回环 | 核对兼容、异常、时序和授权；端口动态分配并记录 PID。不用真实账号，不驱动产品界面。每组结束核对清理，包括中断情形 |
| 2.5 真实 CLI | 读取已有 agy 或另行协调获取的官方 Windows 制品（至多一个选定版本，V/tools/agy/，不改 PATH）。核对版本与来源，`agy --version`、`agy acp --help` 和 ACP 初始化，记录脱敏能力 | 不自行运行全局安装器。官方默认日志、缓存、配置和原生历史的实际落点先确认，临时日志用 --log-file 定向 V。需要安装、本人交互登录、账号写入或消耗额度时先核对授权，避免复制用户凭据 |
| 3.1–3.3 现场 | `shell/dist/AliasAgent.Desktop.exe --profile test --data-root <V/roots> --port <端口> --exit-stdin`，由壳创建唯一子根。使用同构建 aliasagent.exe --profile test --port <端口> methods / call，读 core.ping 与实际账号。真实 CLI 不能被测试夹具替代。重启恢复在同一数据根重启核心或使用可保持的隔离根，不把壳重建后的新空根当原根 | 测试工作区 V/workspace，仅用受控样例；可产生账号历史、额度、工具输出和截图。WebView2 用户数据与工具缓存显式定位 V。使用已配对该核心的 Android 在同一根核对，涉及新增配对、开公网、安装或覆盖应用、切换日常根另行协调。只保留一个可见壳，桌面与移动串行只读取证，退出时核对根清理与监听释放 |

验证输入与记录按任务编号分目录。V/workspace 下每个场景一个子目录，固定输入 sample.txt、sample.png 各至多一份，预期结果 allowed.txt 和核对报告各至多一份；生成图片按一次请求返回的实际项数记账。V/evidence/<编号>/ 每项一份脱敏结果 JSON、每个实测操作 ID 一份回执、每端每个所需状态一张 PNG，原始日志每进程至多一份归档，按运行编号追加，不覆盖旧凭证。工具创建的依赖、日志分片及编译中间文件以该次锁定依赖图、实际构建清单和进程为限，不枚举或清理无关目录。截图排除二维码和有效邀请。清理仅限本次自有临时目录，保留凭证并在任务下引用。无 SVN 操作、额外整库复制或对外发布。

## Risks / Trade-offs

- **会话配置能力随版本变化。** 用真实握手和跨进程证据判断人格、按模型联动的档位、HTTP MCP、计量和原生图片。无具体字段先寻找同语义的协议路径。确实无法等价时记录功能差距、影响与替代方案，不擅自改成单聊版或扩大权限。
- **隔离与原生能力可能冲突。** 验证群聊未领任务时的原生写入和 CLI 钩子、已领后通过桥执行及撤权。若隔离配置不能在不污染用户工作区和账号的条件下成立，属于重大设计缺口；报告实测并在变更方案前征得确认。继续其他可独立完成的工作。
- **共用路径影响 Codex。** 固定同一构建、工作区输入及目标配置对照，保留原命令、目录、超时与事件回归。应用历史和 CLI 历史独立，版本降级不能跨运行器恢复原生会话。

## 新增拦截

本次仅编写计划，未新增运行时拦截。下列是未来必须逐项核对的既有边界，不构成预先批准。若实现确需新增或收紧，编码前逐项说明，实施后按源码行、恢复尝试、实测和范围补记。

| 位置与条件 | 具体后果及恢复 | 最小影响与证据 |
|---|---|---|
| providers.rs 远端新命令来源 | 任意路径可能启动非目标程序。复用主机发现及既有未改变的配置 | 仅该命令变更，2.2 核对原值、合法路径与本地配置 |
| acp.rs 启动、认证或会话不匹配 | 无运行器无法执行，错接会话会串入他人历史。尝试受支持的发现、恢复与加载，保留暂时失败的绑定 | 仅对应请求，2.2、2.5、3.1 核对，目录、计量、零散未知通知都不是停止理由 |
| acp_group.rs 群授权与隔离 | 绕过认领会产生未授权写入。验证限制能力，恢复当轮受管连接，区分懒加载与真正失联 | 仅无法安全执行的操作或成员步骤，不影响单聊和独立成员，2.3、3.2 核对 |
| bridge.rs、delivery.rs 过期身份和迟到结果 | 旧身份可越权或覆盖新状态。按当前绑定重新获取有效输入，旧决定不得重复交卷 | 仅旧调用或旧写入，2.3 核对取消、换任后继续 |

## Migration Plan

无需改库或迁移旧账号。新目标按需启用，保留原安装目录与配置备份。升级前后核对旧模板、旧 Codex 线程及 HTTP 目录。回退先结束自有在途任务，保存一致的配置、数据库和附件快照，再切回已保留版本和匹配的数据副本。明确说明回退可能看不到新目标和新历史，覆盖使用中数据须另行授权。不得自动卸载 agy、删除用户会话或回放旧工具。

## 工件历史

2026-12-14 首次设计。回读时校正源码与工作授权文档的相对路径。区分原规范、Rust 实际路径、历史受控验收与待验证的 ACP 能力。

2026-12-14 严格校验复核。将原有长条文的条件与结果就地归入对应场景，保留原要求标题和历史场景。明确空模型校验只适用于要求填写模型的目标，避免与本地默认模型冲突。

Apply 2.1 依赖准备补充（2026-12-14）。本机缺 cargo、global.json 要求的 .NET SDK、curl 和 tools/rg.exe，只有 VS 2022。V=E:\AliasAgentChecks\add-antigravity-external-agent\1ce44a1-dev01。允许开发期间先取官方工具链文件到 V/tools、V/downloads，Rust 安装根 V/rustup、V/cargo，.NET SDK V/dotnet，缓存 V/cache，vcpkg 只读复用现有端口定义，安装与中间产物在 V/vcpkg，必要时用 VS 2022 生成器执行同一 sidecar 脚本，记录与默认构建差异。仅本次进程设置路径。构建期按项目要求从本机已安装 rg 复制一份到 R/tools/rg.exe，结束清理本次副本。无全局安装或现有配置覆盖。编译及测试均在开发完成后。

### 新增拦截（Apply 实际差异，行号以各任务完成时为准）

- **1.1 远端命令来源**。rust/core-host/src/native/store/providers.rs:128–151。远端更换为任意本机程序会使主机运行非目标命令。复用已有命令、留空、agy 或自动发现路径，只有其他新路径由移动写入时拒绝，保留本地配置。对照 check_mobile 与 save 的同锁调用，测试见 2.2。
- **1.1 已引用的本地名冲突**。同文件:176–179。新增同名登记会使现有内置模板被重定向。优先保留已有同名登记，仅拒绝占用正在使用的本地名称，可换名登记。对照 templates.rs:21–33 的查找顺序。更换执行来源时不沿用旧模型目录，保留手输和本地默认选择。
- **1.2 ACP 帧和归属**。rust/core-host/src/antigravity_execution.rs:28–50、74–114。跨会话命令、未请求的反向答复会误发至当前 Agent，超 48 MiB 帧不能在既有有界通道内重组。按请求方向和原生 ID 关联，正常大消息分片，非 JSON 只发诊断。仅该 ACP 进程失败回收，原 Codex 不变。
- **1.3 会话归属与委派**。rust/core-host/src/native/chat/external/delivery.rs:35–43、70–74，跨执行器或不同命令及工作区不能恢复旧原生 ID，否则串入错误会话；改走首轮情境。chat/model.rs:916、954–959 延用旧网关实验和无法传递工作授权的受委派运行器边界，仅这些入口受影响，正式成员、群主与正常应用工具仍走标准路径。
- **建连与会话** external/acp.rs:61,174–224,339–370，程序/握手/帧无效或会话错配时不能构造有效会话。尝试 PATH 与标准路径、resume 或 load。仅 -32002 且非保留请求可重建。
- **权限裁决** acp.rs:226–252，仅当前执行、当前 ID 和当次选项可授予，群内只放行应用桥；无安全选项则取消该请求，避免串权或永久许可，不直接终止独立请求。
- **显式配置** acp.rs:276–334,512–560，显式设置被拒或生效值不符时报告，避免静默换模型。缺指令能力尝试隔离主 Agent，缺必要 HTTP MCP 无法执行依赖工具的请求。空值和无工具场景独立。
- **终态** acp.rs:390–471，停止、纠正耗尽或未完成的回复不能推进水位，先尝试协议取消再回收进程。依据实际 setup、turns 调用链，现场另验。
- **图片与工具去重** external/acp_events.rs:195–228 仅跳过同轮同内容图片、无调用 ID 的不可关联活动。events.rs:6–26 不用 Codex 历史路径猜测 ACP 图片，仍尝试明确路径和字节，links.rs:164 保留正文引用。tools/picture.rs:148 排除无 HTTP 生图接口的 Antigravity，其他网关继续。

### 1.6 设计补记

external/acp.rs 在启动时装配 Role，使用 external/bridge.rs 的当轮目录及重连身份。D/external/<会话和成员摘要>/ 下 .agents/agents/aliasagent-<摘要>.md 每执行一份，结束移除。群聊进程仅改子进程 HOME 和 USERPROFILE，D/external/<摘要>/home 可留存官方 CLI 管理的历史和登录状态，不读取或复制用户凭据，实际 W 由工具桥访问。单聊回退主 Agent 仅改变启动目录，session.cwd 仍用 W。CLI 日志送空设备，宿主保留脱敏摘要。依据官方 ACP 对 hooks 和免询问策略的说明，独立验证登录共存与主 Agent 生效。

### 新增拦截（1.6）
1.6 复用 1.3 的 external.rs::setup，在协议断线时调用 acp.rs::disconnected 和 Guard::renew，一次重连只在尚未投递前发生。
- **群成员原生能力** acp_group.rs:24–67,75–81 自定义主 Agent 只列桥，独立 home，原生命令、编辑等不予授权，避免绕过 work::snapshot。实际工具由原 Binding::call 和工作权限提供，单聊不变，CLI 是否执行该声明待 2.5、3.2。
- **失效身份** external.rs:124–130 和 bridge.rs:76–89 仅投递前断连重建一次并撤销旧 token，避免旧进程进入新轮。目录惰性加载只诊断，不作放行前置。

### 新增拦截（1.7）
- **过期探测** ProvidersPage.tsx:104–178 仅忽略已删除或被后来请求取代的提示，防止错误回填，最新请求仍刷新。TemplatesPage.tsx:254–262 使用活动标记，保留本地默认与手填。
- **非网关字段** manage/logic.ts:205 不向外部提供方发送残留密钥，HTTP 继续提交。ImageModelPicker.tsx:26 只排除不实现网关接口的外部目标，避免误送图片请求。

### 1.9 夹具接线

rust/core-host/src/antigravity_execution.rs 的 cfg(test) 编译分支为受控 PowerShell 对端提供入口，测试文件固定从仓库 test/integration 读取，PowerShell 使用 -NoProfile，工作目录为非 C 盘 TEMP，无模型或账号访问。正式构建不加载此分支。

### 1.4–1.6 及 1.9 现场修正与新增拦截

- **不再把 MCP 包装器注册为原生工具**。Windows agy 1.5.30 实测工具注册表不含 call_mcp_tool。acp_group.rs:34 采用 excludeDefaultComponents 和空原生工具集，随 ACP 注入 HTTP MCP，保留自定义角色。acp.rs:511 只在群执行返回单行明确的组件解析失败时报告构建错误，避免无效重复交卷。见 agy-first、history、agy-read。
- **一次性权限**。acp_events.rs:15–48,118 解析 ServerName、ToolName、Arguments 并按同轮 toolCallId 合并请求。acp_group.rs:72、acp.rs:263–294 与 bridge.rs:76 核对结构化服务器、工具和活动目录。真实 MCP 读文件也用 execute，不能只用 kind 判定。原生命令或仅伪装标题不获群授权。实测 agy-third 取消后 agy-read 成功，swapped 撤权后 write_file 被工作板拒绝。
- **会话恢复**。acp.rs:478 把动态公告和角色作为本轮状态独立传入，协商可用时同时追加系统指令。更换群主不需更换会话。mixed1 未识别更新，mixed2 和 swapped 分别读对 LIME 和 PEAR。
- **测试及帮助**。补全 methods.json 参数表。acp_tests.rs 增加当前真实字段、命令缺失、完整目录、空集、身份更新及撤销断言。复核其他工具和旧配置分支，未发现未修复的误拦截。


### 1.13 与 2.7 验证补记
仅在原 1.9 的 rust/core-host/src/native/chat/external/acp_tests.rs 内，用 Cargo 自身作 --version 探针，内存通道控制两次 ACP 宿主连接。无外部模型、凭据复制或服务。V/temp 下的测试根由夹具清理，V/evidence/reconnect.log 保留用例结果。真实 GUI 和混合身份另列。
3.4 仅复用 3.2 的 --exit-stdin、ALIASAGENT_TEST_RUST_ROOT、同端口、workspace.show 与只读 PrintWindow，保留 V/evidence/scope-reopen*，不重发用户任务。
1.14 与 2.8 同 1.9 acp_tests.rs，读取夹具默认模板并覆盖自有临时数据库的成员工具子集。直接用内存桥回读目录和交卷结果。无真实网络或模型调用，释放 V/temp 测试根，保留 V/evidence/role-catalog.log。

### 3.1–3.4 Magpie 实测补记
用户要求完成实际测试。V/workspace/magpie 作为新场景工作区，V/evidence/magpie-live 下按 CLI 操作名保存请求、脱敏回执、截图、图片回读及散列，保留原根 D 的会话与已登记 AgyExplicit。仅在 test 根经 CLI 新增 MagpieLocal（本机 127.0.0.1:3425，非用户密钥占位值）、隔离模板、会话及群，模板指定生图目标。只给本次测试进程设置 OPENAI_BASE_URL 指向该网关的 /v1，用 Codex App Server 与 HTTP、agy 协作，不复制用户凭据。可能使用模型额度，生成单个测试图片并保留历史，未知计费结果不重发。确认同根回读和退出。3.4 仅复用 CLI 及只读截图能力，3.3 不主动配对。
3.5 为 3.4 既有测试壳进程单独传 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--force-device-scale-factor=0.45。只改变隔离壳的渲染比例。复用同根 78、81、92 号消息，在 V/evidence/magpie-live 保留 CLI 回执、截图和散列，不改应用、不模拟输入。3.2 原拟传网关基址的组合启动命令被策略拒绝，首个测试壳使用普通参数，仅用 AliasAgent HTTP Provider 连网关。
3.6 使用与 3.5 同一 V 与只读选取方式，仅将 --force-device-scale-factor=0.45 调为 0.35，保留原截图，另存 fit-original.png。不改应用配置。
3.7 保持相同数据根及窗口大小，使用 --force-device-scale-factor=3.05，触发 web/src/layout/phone.ts 的小于 640px 条件和 GroupView.tsx:323–340 的首屏自动跟随，另存 narrow-original.png。仍为 Windows 桌面壳。
3.1 单独建立不带应用工具的图片模板和单成员测试群，工作区 V/workspace/magpie。只在正式入口已经提供并获授权的原生生图可用时请求一次，不能用 HTTP、命令、文件或其他工具替代。保存 magpie-live/native-art* 证据。
3.8 复用 3.2 的 test 根和原群 d0f76f6d-2070-488f-ae88-005937f4c005、原成员 CodexQA（用户自行完成隔离登录），不传任何代理或凭据。仅在该测试群用 group.member.add、group.update 和 group.send 追加 DeepSeekQA、修改公告、发送验证消息，计入真实模型用量，不修改日常用户配置。V/evidence/magpie-live/trio-* 为 CLI 证据和只读截图，沿用 3.7 的自动跟随，保留用户登录。

### 用户确认的 Codex 兼容修正（1.15、1.16、2.9、3.9）

3.8 在未改动的 Codex approvalPolicy=never 下登录成功，CLI 0.165.0 将读文件与提交群反应均判为需审批，导致交卷失败。已获授权对 AliasAgent 自己的当轮桥逐工具配置，保持不弹审批、群授权、沙箱及其他服务现状。官方 [MCP 配置](https://developers.openai.com/codex/mcp/) 提供按工具 approval_mode 的设置。若缺少当轮工具，则不为该项附加审批声明，沿用现有工具目录。此次不新增拦截。

- 1.15 修改 rust/core-host/src/native/chat/external/bridge.rs，为 Codex 适配器提供 Guard 的当前目录名，供外部执行器消费。修改 rust/core-host/src/native/chat/external.rs，在 thread/start 及 thread/resume 请求的 config 里只为 mcp_servers.aliasagent.tools 的实际工具设置 approval_mode，使用结构化映射，绝不拼入命令、持久化到用户配置或影响 provider.probe。服务地址仍由 app_server.rs::settings 绑定当轮回环能力，权限仍由桥端和工作板决定。修改 Docs/user-guide/external-harness-agent.md，说明产品的 MCP 审批与工作授权边界。
- 1.16 仅在同一 external.rs 的 cfg(test) 测试模块新增目录、角色和审批声明回归。2.9 复用 V/cargo 与 V/rustup，cargo test/build --offline --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core 更新 target/debug 的测试和开发核心。V/evidence/magpie-live/approval-* 留存日志与哈希，不重建无关壳和 Web。
- 3.9 复用 3.8 的 CLI、端口、根和凭据。记录 group.chain、group.step.retry 与 group.task.get 等操作到 V/evidence/magpie-live/retry-*，若纠正重交不能重新读取原文件，使用单独定向读取请求验证遗漏。只查验样例，绝不写入个人文件或重做生图。保留可读历史并礼停。失败时保留原状态、记录失败点，禁止自动整群重发。

3.9 重启后仅保留 group.task.get 历史，group.chain 返回 idle 无步骤。group.rs::claim 找不到内存 pause 时原样返回，故按缺口定向交卷。3.10 沿用同一窗口、成员、工作区与凭据，不另起应用。3.9 成功后才有已保存的 Codex 线程，需用一次 group.send 定向读取不同的 V/workspace/live/result.txt，覆盖 thread/resume 新桥，增加一次真实任务用量。用 group.task.get、group.chain 和隔离目录会话 ID、只读截图核实，V/evidence/magpie-live/resume-* 仅保留非敏感结果。完成后与 3.9 一并礼停，回读工作区散列，不修改成员或永久配置。

3.11 沿用 3.5 的只读缩放和 3.9 的组内导航，原测试壳退出后用 test 数据根和 18473 重开。按 group.task.get 同一操作和窗口核实 124，保留 V/evidence/magpie-live/reopen-* 截图和清理结果。无新增模型调用、数据修改或持久配置变更。

### 2026-12-14 补证 1.17、1.18、2.10、3.12–3.14

- V 为原验收目录，A=V/avcheck，E=V/evidence/android-live。仅任务临时工具。1.17 A/build.ps1 使用本机 Android SDK 36、Android Studio JBR 和 Kotlin，读取 android/app/src/main 的 MainActivity.kt、PairingAddress.kt、ImageSelection.kt、ScannerActivity.kt、AndroidManifest.xml、res 及 src/acceptance 网络策略。在 A 下生成一次性应用副本、构建中间目录、验收签名及 APK。仅加入启动时从包私有文件消费并删除 CLI 邀请的入口，复用 PairingAddress 和 connect。受限于验收域名的现有信任策略。仅测试环境可用，正式版不变。依赖可从 Maven Central 下载到 A。A/avd 下一个临时 AVD，A/user 为用户目录。A/relay.py 仅回环代理 HTTPS 与 WebSocket，由 scripts/new_mobile_acceptance_tls.ps1 在 V/temp 生成一次性证书。不开公网，不改系统证书与网络设置，临时材料结束后回收。
- 1.18 A/fault.ps1 仅匹配 CLI 核验过的测试核心下本次新建的 agy acp 及特定群成员角色。启动早期只中断一次，若无目标不触碰其他进程。3.13 按原 Windows 壳启动参数发送一次新的群恢复验证到原群，只读测试样例并确认未获权的原生写入和命令不可用，记录 PID、退出、工具与回执，礼停。3.12 核对原 native-art-1 与正式创建、升级和真实工具目录，不构造虚假旧会话，不重复计费。两项证据存 E。
- 2.10 在 A 使用原 Rust 工程的 mobile-fixture 特性构建一份测试核心，保留原开发核心。3.14 先退出桌面，使用同一 test 数据根单独启动测试核心，原根额外临时使用 mobile-fixture.json、mobile-fixture-ca.pem、mobile-fixture-port。CLI 控制 mobile enable/pair/status/revoke/disable 与 workspace.show，模拟器仅做安装、启动、回环传输、只读截图。只用一次临时邀请，不在报告中保存。结束撤销本设备、关闭入口、清理临时文件与进程，回读端口和磁盘。证据 E/reopen*、E/mobile* 等。配对和撤销会写入测试设备状态，不影响日常数据。
1.19 仅修正 A/build.ps1 生成 A/src/MainActivity.kt 的定位。2.11 复用原 APK 资源、签名目录和 TLS，续编译并检查原始清单和授权入口，与发行 APK 无关。
1.20 仅改 A/fault.ps1 的进程读取方式为按 PID 直接读取并预热，保持原身份和时间窗。2.12 观察本机同一父进程的查询时间。3.15 对照 3.13，原群同一只读操作，新请求 ID，观测文件 E/cut/，不重跑已通过的其他范围。
2.12 WMI 直读仍需 790.966 毫秒。1.21 A/fault.py 仅切换到进程库，A/lib 从 PyPI 获取匹配本机 Python 的 psutil Windows wheel 并核对 SHA256，解包在 A/lib。2.13 同一 PID 无中断计时。

### 3.15 真实故障修正
- 实际 74684 在启动约 78 毫秒后被本次测试中断，退出 15。原宿主返回 acp_job_failed。83080 为同群另一轮，虽提交 136，原任务仍为 member_failed。原授权的一次投递前恢复未覆盖 attach 竞态。
- 1.22 仅修改 rust/core-host/src/antigravity_execution.rs 的启动错误传递和 rust/core-host/src/native/chat/external/acp.rs 的首帧识别。若进程状态可确认已退出，传给业务侧退出事件，供 external.rs::setup 按原有预算恢复；无法确认退出仍报 acp_job_failed。不改变进程隔离、其他执行器和投递后语义。1.23 仅修改 rust/core-host/src/native/chat/external/acp_tests.rs，按原测试夹具模拟首帧与重复退出。无新拦截。
- 2.14 复用原 cargo test/build --locked --offline 与 A/rust 的 mobile-fixture 构建，覆盖两份测试开发核心，保存 E/fix* 输出。3.16 同一核心数据根和样例，E/after/ 记录进程与 CLI 回执，只变更修复后的制品及去重标识，同组终态、截图与清理按 3.13。无新增生产配置。
3.14 的正式 Web 仅允许桌面定位。2.15 在原 web 运行 Vite build --mode paired-acceptance --outDir A/paired/web/dist，3.17 仅把移动测试核心的 ALIASAGENT_PROGRAM_ROOT 改为 A/paired 并配套 --web-root，重启已配对的同一模拟器应用。原配对、CLI、根和回环服务均保持，截图见 E/phone-*。Web 测试模式只允许本机 CLI 导航，不允许移动设备发控制请求。
2.15 A/paired 按 sidecar_path.rs 的独立布局复制 build/dev-native/current.txt 指向的唯一 sidecar.dll 至 A/paired/native/sidecar.dll，保持原哈希。
2.16 经 llvm-readobj --coff-imports 证实依赖 libcurl.dll 与 zlib1.dll。复制同一 build/dev-native/current.txt 指针目录内这两个 DLL 至 A/paired/native，核验哈希与工作进程加载。重开同一 test 配对核心，保留首轮已通过的消息截图。
3.18 原隔离群 d0f76f6d 临时由 AgyQA 换为 AgyPeer，使用 group.update、group.send、group.chain、agent.cancel、group.task.get 核对手机客户端在途任务、停止和换任。仅一次新只读任务，可能消耗模型额度，结束恢复原群主。3.19 在独立模拟器和核心退出后以原桌面参数回读同一任务，不重发。保存 E/phone-* 与 E/pc-*。
