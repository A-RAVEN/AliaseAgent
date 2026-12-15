# Antigravity 与 Codex 对齐

以 [设计与路径表](design.md) 和 [需求变更](proposal.md) 为准。任务未执行。每项开始前按编号告知行为及验收方法，对照基线与设计，完成时逐项追加实际文件、输入输出、差异、影响和证据，立即勾选并汇报。历史只追加。返工另编号关联原项并逐条加粗写明禁止新增狗屎拦截。纯工件修订记入历史。

## 1. 开发、文档与测试代码

本组全部完成后才编译和执行验证。每个代码任务的最后一步均需对照基线与实际调用链审查拒绝、取消、失败传播、跳过及延迟路径，记录是否发现狗屎拦截、恢复方式和证据。发现误拦截先纠正复查；确需新增或收紧时事前逐条说明，并在设计「新增拦截」补齐行号、后果和证据。

- [x] 1.1 扩展 Provider、模板、成员、会话与管理 CLI 合同。审查已登记与本地解析、命令可信来源、旧名称冲突、空模型、建议工具、显式空集和配置读写，核对既有 HTTP 与 Codex 字段不丢。
  - 已改设计表中 5 个文件。审查 providers.rs 的远端同锁校验、名称冲突与探测，templates.rs 的目标列表、空模型和工具覆盖，members.rs、sessions.rs、methods.json 的消费者。git diff --check 干净。两项边界已记设计，未发现误拦截，实际 ACP 接口由 1.4 提供。
- [x] 1.2 实现宿主受管 ACP 操作。按代码核对双向 JSON-RPC、请求 ID、分帧、stderr 脱敏、超时、取消及进程树归属，保留 Codex 命令范围。
  - main.rs、execution.rs 分发独立操作，antigravity_execution.rs 持有 OwnedJob。核对 Wire 双向 ID、select 取消和输出关闭，未发现误拦截。协议验证见 2.2。
- [x] 1.3 抽取共用外部执行和投递路径。沿单聊与正式群聊调用者检查绑定、工作区、可见增量、压缩豁免、成功水位、重建及跨提供方切换。旧原生 ID 只传给原执行器。
  - 按设计表 5 个文件接入 Runner 和 Delivery 绑定。检查旧无标签 ID、成功后持久化、失败前退出、旧重试与跨类型切换、群主角色独立于绑定。git diff --check 通过，未发现误拦截。
- [x] 1.4 实现 agy 发现、协商、身份诊断、模型与档位、人格、权限响应、新建、恢复和停止。检查探测无模型提示，恢复重放和实时事件相互独立，认证错误不丢会话。
  - acp.rs 完成发现、协商与请求循环。复查 setup、models、session、prompt 与 Wire，探测不发提示，load 期间不入账，错误不推进；边界见设计，未发现额外误拦截。Role 和事件消费由 1.5、1.6 接上。
- [x] 1.5 合并 ACP 事件与图片产物。核对私有思考、活动参数、工具顺序、正文终态、用量缺失、桥读图、生图防重及原生导入的来源和可见范围。
  - acp_events.rs 按调用 ID 合并，复用 events.rs 的活动、私有过程、桥读图和终态。查 links.rs 与 picture.rs、resources::import_bytes 的成员归属与内容去重，未发现误拦截。git diff --check 无错误。
- [x] 1.6 复用 MCP 与群工作授权。按工具目录和真实调用者检查身份绑定、角色切换、懒加载、隔离、沟通、交卷、纠正、重连和撤权，保证群内原生能力不能绕过工作授权且授权内工具可用。
  - acp_group.rs、bridge.rs、group_prompts.rs 及 setup 接线完成。复查工作快照、提交锁、目录、断线、纠正耗尽和 Drop 撤权，未发现误拦截。真实主 Agent 限制和登录尚未证实，不作为群隔离通过证据。
- [x] 1.7 完成共享 Web 管理与聊天界面。对照桌面和窄屏入口核对首启、Provider、模板、探测竞态、手选工具、群成员类型、原生上下文说明和错误恢复。
  - 核对设计 8 个 Web 文件和 group/model 消费者，整表保存、手选空工具、首启默认、异步回填与旧目标分支均检查。git diff --check -- web 通过，未发现误拦截。
- [x] 1.8 更新设计表所列用户指南与 README。逐条对照真实参数、权限、安装与登录、工作区、费用、图片、会话丢失、排障及两端示例，区分 CLI 与桌面版。
  - README 及设计表 7 份指南对照模板列表、命令发现、ACP 协商和双端操作。保留 Codex 指南，标注群身份与原生图片未实测，git diff --check 通过，无新增运行拦截。
- [x] 1.9 编写受控 ACP 对端和 Rust 测试代码。核对覆盖协议双向请求、旧配置、重启、迟到事件、权限、并发身份、图片去重和进程释放。夹具仅用于协议测试，断言来自已确认行为。
  - 宿主 Wire、Windows 管道夹具、store 兼容性、模型与认证、权限来源和并发事件共 6 个测试。复查夹具命令仅 cfg(test)，断言依据协议及原工作授权，未新增产品拦截或发现误拦截。重启后真实续聊仍在 3.1。
- [x] 1.10 编写前端组件与逻辑测试代码。检查宽窄屏表单选择、目录失败可手填、草稿保留、来源标签、旧配置与隐私断言，列出对应测试名。
  - 5 个测试文件覆盖 Antigravity setup and provider draft（390、1280）、local Antigravity retains a manually typed model、preserves unrelated providers、members show their actual runtime 及跨目录图片选择。复查 stub 恢复、失败草稿和隐私断言，未发现误拦截。

- [x] 1.11 返工 1.2 的 Wire 恢复失败绑定，仅成功响应绑定。2.2 验证 -32002 后可新建、认证失败不重建。
  - 发现并消除丢失重建误拦截。antigravity_execution.rs:47–72 失败只清 pending，成功才绑定。复查 acp::session 和 Wire::encode，未扩大拒绝范围，git diff --check 通过。
  **禁止新增狗屎拦截**

- [x] 1.12 返工 1.7，TemplatesPage 的目标标签兼容旧模板缺省 provider，保留原空字段。
  - TemplatesPage.tsx:750 将旧模板缺省 provider 映射为空标签，核对 447、750 两个调用者和 git diff --check，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.13 返工 1.9，补 2.3 群成员投递前断线的受控宿主管道，核对旧桥失效、恢复一次、权限选择与唯一投递。仅改 acp_tests.rs。
  - acp_tests.rs:7–156 经 cfg(test) 进入 external::setup、Client::prompt 与 Guard::renew，核对拒绝范围、重试次数、关停及失败时夹具回收。未发现误拦截，无正式代码变化。git diff --check 通过。
  **禁止新增狗屎拦截**

- [x] 1.14 返工 1.9，补 2.3 角色与工具覆盖层的精确目录断言，验证 MCP 同一交卷 ID 重放、异 ID 重交与群主派工或成员沉默。仅测试代码。
  - acp_tests.rs:159–260 使用隔离成员的空集、默认与子集，独立从 tools::names 和模板求交集。核对 bridge.rs:178–244 交卷缓存、单次决定、无效重交与 Drop，无生产变更。git diff --check 通过，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.15 返工 1.3 与 3.8 实测 Codex CLI 0.165.0 的 MCP 审批冲突。仅给 AliasAgent 当前绑定的桥工具配置逐工具审批，兼容创建和恢复，保留群授权、只读沙箱和用户配置。
  - external.rs 的 setup 将同一 Guard 传入 open_thread，start/resume 共享按目录生成的 config，bridge.rs 复用目录名。核查 catalog 刷新、只读沙箱校验、Binding::call 的有效轮次、工具和工作授权及空目录路径，未新增拒绝或重试条件，未发现误拦截。已更新外部执行器指南，git diff --check 通过。
  **禁止新增狗屎拦截**
- [x] 1.16 返工 1.9，补当轮目录、声明与恢复参数及空集、群主、成员、特殊工具名的测试，验证没有引入其他服务权限。
  - 新增两项 cfg(test) 测试，覆盖创建与恢复共用的 codex_thread_params、角色权限、隐式 group_react、空目录和带点的工具名。复核测试仅在测试模块创建和释放 Guard，没有生产拒绝、延迟或跳过路径，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.17 返工 3.3。制备仅限 E 盘的移动验收包入口、临时 AVD 和 TLS 转发脚本，不改变正式版和日常设置。
  - A/build.ps1、avd.ps1、relay.py。核查 CLI 邀请只从应用私有文件一次性读取，仍经 PairingAddress 校验和原 connect，无邀请回到原入口。本机中继只绑定 127.0.0.1，限制在验收域名，不接管其他应用流量。未修改正式源码，未发现误拦截。
  **禁止新增狗屎拦截**
- [x] 1.18 返工 3.2。制备用于一次真实投递前故障的观测脚本，限隔离核心本次的 ACP 子进程。
  - A/fault.ps1 用本轮核心 PID、正式 agy 路径、acp 参数、成员角色名、启动时间和存活句柄核对后仅对新启动的一个测试进程制造断线。核查当前进程退出和无目标时均不干预其他任务，不修改产品中断路径，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.19 返工 1.17，改为仅在 onCreate 插入一次邀请入口，避免改动已有回调。
  - A/build.ps1 改在 onCreate 范围内的第一个位置插入。entry-diff.json 记录仅 1 处，将其还原后与原文逐字相同。核对后续回调未改变，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.20 返工 1.18，按 PID 定位该测试进程，保留所有身份检查与原断线窗口。
  - 仅把 Get-CimInstance 过滤查询换成 ManagementObject 按 PID 读取，预热父进程读取。查询失败仍跳过不明确归属的对象，父进程、路径、命令、角色、时限和单次故障均未放宽。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.21 返工 1.20，改用 E 盘隔离 psutil 读取相同字段，保留故障前安全检查。
  - fault.py 以核对 SHA256 的 psutil 7.2.2 替代 WMI，枚举父进程直接子项，逐一核对创建时刻、PID、父 PID、路径、ACP 命令、角色和文件。只结束首个合格进程，进程不存在或身份不明不操作。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 1.22 返工 1.3、3.15。进程托管失败时若已取得子进程退出状态，在首帧正确传递并沿用群投递前断线处理。
  - antigravity_execution.rs 对 attach 失败的子进程读取实际退出状态并记录 PID、状态和错误。acp.rs 首帧退出与普通退出共用 process_exit。复查 Run::next、setup、Guard::renew 和投递逻辑，确认仅解除原过早失败，普通管理失败语义不变，未发现新增误拦截。
  **禁止新增狗屎拦截**
- [x] 1.23 返工 1.13，补首帧退出、管理错误、两次断线的协议测试。
  - acp_tests.rs 调用真实 setup，连续首帧退出只准两次启动，普通管理错误只启动一次，均无写入并释放运行记录。复查 cfg(test) 及 work_turn 生命周期，未增加任何产品跳过、延迟或退出路径，未发现误拦截。
  **禁止新增狗屎拦截**

## 2. 功能验证

先按制品、数据根和操作 ID 复用已有证据，按 [测试说明](../../../Docs/TESTING.md) 与设计第 5 节在非 C 盘准备隔离环境。验证结果分别记录，单项失败继续独立验证。每组回收自有进程和端口，核对临时目录。

- [x] 2.1 用 `.\run.bat -BuildOnly` 构建，核对 Rust 宿主与 CLI、Web、桌面壳及原生依赖版本和文件散列，记录构建输出、实际目录与退出码。
  - run.bat -BuildOnly 完成 Rust，默认 VS 2026 不可用。按设计替代为 VS 2022、CL=/utf-8、vcpkg curl 8.13.0/zlib 1.3.1、Catch2 3.11、.NET 11.0.100。独立脚本均已生成 sidecar、Web 与桌面壳，见 V/evidence/{build,sidecar2,web2,shell}.log、hashes.json。CLI 帮助参数补齐后另构建。默认入口仍依赖 VS 2026。
- [x] 2.2 运行 Rust 配置和 ACP 协议测试。核对仅有 App、命令缺失或路径含空格、无登录、模型切换、缓存失效、超时、交错通知、权限请求、恢复重放、丢失重建和各阶段取消重发；确认无重复终态、进度误移或孤儿。
  - 补测 interrupt.log 两项均通过。业务管道在 initialize、新建、load、resume、设置、prompt 和 close 悬挂时取消并重开，旧帧不串轮。换命令时丢弃过期目录，同命令保留。真实 CLI 中途取消与重发另见 3.1。
  - 已跑 Windows 对端、业务层注入及真实按次恢复。命令缺失、含空格的 pwsh、无登录、换模型档位、迟到 ID、重放不落库、超时回收、丢失重建、取消及重发通过。未逐一注入每个握手子阶段的取消，保留部分待验。
- [x] 2.3 运行工具桥与混合群回归。独立枚举运行时应用工具及角色集合，按模板和覆盖层求预期目录，比对桥端与实际调用。核对两个同名服务并发、换任、旧令牌、连接恢复、纠正耗尽、图片回执、防重复提交及未领/已领/撤权后的文件事实。
  - 功能回归通过。原全目录与空集、并发、图片回执、撤权及纠正耗尽记录，加 2.7 主动断线重连、2.8 角色目录和交卷重放。现场 native-scope 未认领，两次 write_file 拒绝，scope-files.json 无目标文件，agy-work 已领写入成功，swapped 交付后再写拒绝。此项为受控协议及工具回归，三种真实身份同时参与的现场验收仍缺，见 3.2。
  - 全工具目录与空集、同名并发、旧令牌失效、读图、纠正预算和授权回归通过，见下表。仍缺运行中主动断开再重连、原生越权尝试与完整混合群的独立现场证据。
- [x] 2.4 运行 Web 测试及受影响 Codex、HTTP 回归。核对桌面和窄屏、来源切换、保存重开、空工具与目录失败，旧执行目标、历史及网关凭据不变。组件结果与真实界面分开。
  - 已执行 Web 398 项，397 项通过，唯一失败的 SVG 按 Git 原始 LF 字节单独通过，未修改图标。新增组件和相关 HTTP、Codex、工具与 CLI 测试通过。真实 Codex 模型认证另记 3.2。
- [x] 2.5 在已获授权的官方 Windows agy 上核对版本、帮助、真实 initialize 与认证状态；列明 resume/load、系统指令、会话级 HTTP MCP、模型选项和隔离能力的实际证据。未登录或缺程序时只标出依赖缺口，不能用夹具代替。
  - 本机 C:\Users\jinfan\AppData\Local\agy\bin\agy.exe 1.5.30，--version、acp --help、V/evidence/init.txt、group-init.txt 均确认 ACP 1，resume/load/close、HTTP MCP、_meta.antigravity.systemPrompt.append。provider.probe 实得 8 模型，首项 4 档。隔离主 Agent 使用 tools: []，真实 agy-read 成功取文件并交卷，证明本机身份可用。原生权限隔离强度仍以 3.2 验收。

- [x] 2.6 复验 2.1 的 Web 构建，1.12 后检查 tsc、Vite 产物和退出码。
  - web/npm run build 已完成 tsc --noEmit 和 vite build，生成 web/dist，V/evidence/web2.log。仅提示部分包大于 500 kB。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.7 复验 2.3，串行只跑 1.13 新增回归，检查令牌、次数、命令与写入审批、退出和测试根清理。
  - V/evidence/reconnect.log，退出 0，1/1 通过。首个 resume 断线后再开一次，旧令牌 -32001、新令牌目录可读，投递一次，原生 edit、execute 均拒，群反应允许一次，活动运行数归零，V/temp 无夹具残留。仅模拟宿主断线，未声称实机断线。合计 178 个不同 Rust 用例。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.8 复验 2.3 的 1.14 新增用例。用实际核心测试目录和 MCP 请求，核对四种组合与回收，不重跑其他用例。
  - V/evidence/role-catalog.log，退出 0，1/1 通过。四种目录的集合与数量相符，群主派发 B、成员沉默，同 ID 复用回执，换 ID 重交被拒且纠正数仍为 0。V/temp 无测试根残留。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.9 复验 2.3 和 1.15–1.16。重建受影响的 Rust 核心，仅跑新增测试及受影响的桥和角色回归，核对 CLI 与产品制品、退出和临时目录。
  - approval-focused.log 6/6，approval-build.log 开发核心编译通过，approval-hashes.json 记录核心 D1AC8759，CLI DF799375 与桌面壳 FE18EA15 与原记录一致。测试退出且 E 盘临时目录无本轮残留。对照群角色、沙箱与 ACP 恢复路径未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.10 复验 3.3 准备条件。检查验收包和隔离核心构建、证书、端口与虚拟机条件。
  - 核心 mobile-fixture 单独构建成功，WHPX 可用，AliasQA 指向 E 盘，18473、19466、19467、5562、5563 均空闲。首个 Kotlin 编译失败已保留 build-apk.log，1.19 与 2.11 修正补验。无产品行为变化，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.11 复验 2.10 的 APK 部分，核实源码差异、Kotlin 编译、签名及打包。
  - build-apk-2.log 验收包编译及 apksigner 校验通过，包名 com.aliasagent.mobile.acceptance，原 MainActivity，哈希 B86194D8。入口只一处，原应用未修改，无新增误拦截。
  **禁止新增狗屎拦截**

- [x] 2.12 复验 1.20，仅核对进程查询耗时与身份，不中断进程。
  - 对照完成，cut/lookup.json 身份正确，耗时 790.966 毫秒，不满足时窗，未发送请求。用 1.21、2.13 补验，保留本次不达标记录。未发现产品误拦截。
  **禁止新增狗屎拦截**

- [x] 2.13 复验 2.12，核对读进程时延、路径和命令行。
  - 同一核心 76816、父进程 73288、程序路径和 test 参数匹配，cut/lookup2.json 用时 19.7575 毫秒，低于原有上限。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.14 复验 1.22–1.23 的 Rust 测试和两份核心构建。
  - E/fix-tests.log 四项通过，包含进程树、首帧退出、单次重试、权限隔离、旧桥失效、握手后断线。fix-hashes.json 记录桌面核心 E0F4C4B4、移动验收核心 9D8C64EA。正常管理错误没有重试，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.15 复验 2.10，使用原 Web 工程 paired-acceptance 模式在 E 盘生成可接收移动导航的制品。
  - Vite 构建成功，web-hashes.json 记录验收 Web DAAFD717、普通 82CA69D1。独立目录复用同一份 sidecar。核对 App.tsx:180 和 native/mod.rs:197，仅隔离构建允许本机定位移动群，不改变生产限制。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 2.16 复验 2.15。独立目录的 sidecar.dll 缺两个导入 DLL，补齐原制品配套依赖并核对加载。
  - 两个依赖与原制品散列一致，E/ready-modules.json 确认工作进程 80224 已从同一 A/paired/native 实际加载三个 DLL。ready-core.err 恢复正常，与原开发版工具发现结果一致。原配对仍为 1，未发现误拦截。
  **禁止新增狗屎拦截**

## 3. 真实产品现场验收

以 [PC 操作清单](../add-android-mobile-client/gui-parity.md) 独立枚举受影响项，逐项映射 3.1–3.3，保留实际未覆盖项。每次仅一个可见 AliasAgent 应用，盘点现有实例，使用匹配的管理 CLI 连接已核对核心。产品操作只走 CLI，不使用鼠标、Computer Use、浏览器脚本或 ADB 输入。每个操作按构建、数据根、目标、会话/群/成员与操作 ID 记录请求、实际终态、产物和双端证据；两端串行、同一操作不重复发起。真实调用前确认登录与额度授权。

- [x] 3.1 桌面单聊。用实际 CLI 发现两类目标、建模板、发送连续任务、核对文件与命令结果、工具过程和可用计量，验证人格与模型、停止后重发、同根核心重启后续聊、显式读图、应用及原生图片分别导入和历史重开。记录实际 Codex 对照和 Windows 只读截图，未获得原生图片证据单列。
  - 现场测试已执行，按本项要求单列缺证。3.5、3.8–3.12 补齐实际单成员入口、应用生图及 Codex 对照，历史 92 可回读同一资源。原生生图 101 未提供工具，0 附件，未验证原生生成导入。数据库 v26 顶层统一为群，未把内部独立 single 计作用户可达。无未修复的误拦截。
  - 部分通过。见下表 agy-third、agy-read、agy-resume、agy-work。产品入口 session.create 实际新建单成员群。已验工作区、命令、读图、停止与重启续聊，未验证独立原生单聊或两种生图。
- [x] 3.2 桌面混合群。以真实 Antigravity、Codex 和网关身份覆盖点名、沉默、并发、私有过程、群主换任首轮派工、公告变更、工具桥恢复、工作发布认领与交付。对照同一工作区，核对原生与桥两条路径未授权均无写入、获权后可执行、撤权立即生效。记录群链、工作记录、文件和 Windows 只读截图。
  - 3.8–3.11 补真实三方分步协作。3.13–3.16 补进程启动期断线及真实角色隔离，第一次失败已保留，1.22 修复后真实整轮通过。桥端已实测认领前拒绝、获权写入和命令、撤权再拒。群内原生命令与编辑按设计始终不暴露，证据为实际角色配置、未写入、响应与 2.7 受控原生请求拒绝。没有在真实群内放开原生工具或声称执行了原生写入。未发现残余误拦截。
  - 部分通过。见 mixed1、mixed2、swapped、parallel-check 及两个 binding 会话。真实 Codex 返回 401，隔离配置无 HTTP 网关。未将同类型成员替代为三方混合群通过。
- [x] 3.3 配对 Android。对照桌面清单按相同数据根及资源 ID 串行核对目标、模板、单群聊、工具、附件、停止和换任状态；瞬态在对应操作时分端取证，保存真实 Android 只读截图。CLI 缺入口、未配对、无法截图或现场能力不足均标出具体待验项。汇总双端差异、恢复与清理结果。
  - 3.14、3.17–3.19 已使用真实 Android 16 模拟器和同根 PC 串行完成 CLI 可达范围。6/6 资源 ID 已对照，取消状态同一步骤，两端均读到相关文字与附件入口，角色已恢复。启动配对使用一次性验收包，未测试摄像扫码、模板编辑对话框、目标配置页、群设置详情或图片预览点击。回收结果 E/final-clean.json。未发现误拦截。
  - 待验。已连接的 ADB 服务返回空设备列表，当前隔离核心没有已配对 Android 客户端。无双端同根截图。

- [x] 3.4 复验 3.2 截图。原桌面壳 63036 取证时处于最小化，workspace.show 仅发送导航。确认实例与端口退出后同根重开，使用 CLI 定位已完成的 native-scope，核对窗口、历史、截图及回收，不重发模型请求。
  - 原有窗口最小化与时间线裁切的证据缺口已由 3.5–3.7 补齐。Windows 真实截图 scale-original.png、narrow-original.png 与同根 native-scope 的回复 78、81 相符，非 Android。未发现误拦截，原模型请求没有重新发送。
  **禁止新增狗屎拦截**

- [x] 3.5 复验 3.1、3.4 在默认比例下被裁切的图片与两条原拒绝回复。沿用相同根、相同消息和构建，仅对该测试实例调整 WebView2 显示比例，CLI 重开并核对原图散列和两张只读截图，禁止重发请求。
  - scale-art.png 显示真实原图缩略图，scale-reopen.json 与 art-public.json 及磁盘散列一致。78、81 由 scale-original.png、narrow-original.png 分别取证。PID 63840 退出 0。核对图片与权限显示路径，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 3.6 复验 3.5 截图缺口。0.45 时可见 78 但仍缺 81，唯一调整测试壳渲染比例至 0.35，核实同根同群两条回复、退出和端口清理，不发模型请求。
  - 0.35 实验证实和 0.45 可见区相同，PID 56116 退出 0。fit-original.png 取到第 78 条的写入拒绝，缺失的 81 由 3.7 同根补齐，见 view-audit.json。未改产品，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 3.7 复验 3.6 未显示的 81 号。用原 Windows 壳的窄屏自动跟随，通过 workspace.show 导航，核对原拒绝内容、序号、窗口归属和退出。不能作为 Android 证据。
  - narrow-original.png 由 PID 59632 的可见 Windows 壳取得，core 57888。可见 allowed.txt、QA 和 execution_permission_required，匹配 81 的原文和 AGY-CHECK。view-audit.json 确认同根、同群、同消息 ID，退出 0，18473 已释放。无产品变更，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 3.8 复验 3.2 原群 CodexQA 401。沿用已由用户登录的成员目录与原群，加入已验 Magpie-DeepSeek 模板，Antigravity 群主只点名这两人。按新的公告核对实际回复、其他成员沉默、路由、错误、私有过程与 CLI 同根截图，退出回收。
  - trio-audit.json 和 trio-phase2.png 已完成三方登录、路由、回复与沉默的核对。原触发 102 的结果仍为 member_failed，发现既有 Codex 审批误拦截。1.15 仅改本桥当轮工具，3.9 按缺口恢复交卷，未重发已成功步骤。原任务与后续任务分别计证，非整轮一次通过。
  **禁止新增狗屎拦截**

- [x] 3.9 复验 3.8。优先对同一 group.chain 中原可重试的 Codex 步骤用 group.step.retry，核对原生身份、MCP 工具返回和公开提交，避免重复已成功的派工。如恢复只重交旧结果，独立补最小文件读取缺口。检查界面、权限和清理。
  - retry-chain.json 证实重启后无暂停步骤，原任务失败仍可读。触发 116 仅点名 CodexQA，retry-audit.json 核实 read_file 完成、group_react 成功、审批拒绝 0 次，118 回答 PINE-631 和 Violet-482，121 群主总结，completed/all_passed。retry-result.png、retry-completed.png 分别取证。工作区 3 份文件不变，PID 69068 礼停返回 0，18473 释放。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 3.10 复验 1.15、3.2 的恢复分支。3.9 新建了 Codex 线程，以同一成员在另一份样例上调用 read_file 和 group_react，确认本次确实复用线程、重连后可公开回复且工作区未变。与 3.9 同组清理。
  - resume-audit.json 与 retry-audit.json 同一线程 01a273e8-1b71-71c3-b637-2b9b2eaab288。122 触发，read_file 完成、group_react 公开 124 AGY-OK，completed/all_passed，无审批拒绝，散列一致。与 3.9 一并回收。恢复路径未发现误拦截。截图停在 122，按 3.11 补。
  **禁止新增狗屎拦截**

- [x] 3.11 复验 3.10 的截图。窗口停留在 122，按原端口和同根重开回读 124，保存可见结果、工作区和进程清理凭证，不重发模型请求。
  - PID 65436 真实 Windows 窗口，reopen-ping.json 同根，reopen-task.json 同 ID，reopen-result.png 可见 CodexQA 1 次调用及 124 AGY-OK。reopen-files.json 三文件不变，退出码 0，reopen-clean.json 无实例及监听。未重发，未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 3.12 复验 3.1 真实入口。核实单聊创建与历史迁移、真实运行器原生生图的可用工具及附件回执，不用假记录代替。
  - scope-verified.json 核实数据库版本 26，6 个顶层群，独立 single 为 0。sessions.rs::create 及 database.rs:76、101 证实旧版顶层也在升级时统一为群。实际 native-art-1 序号 101 无原生工具、0 附件。应用图片 img_069946f8-8629-4f3a-9ca6-9eada74983d9 是无扩展名资源，实际落盘 2233428 字节，重开 ID 和长度一致。未新增或扩大拦截，未发现误拦截。
  **禁止新增狗屎拦截**
- [x] 3.13 复验 3.2。用真实 agy 进程断线验证恢复、授权和单次交卷。按父进程和当轮身份定位，取证并清理。
  - 原触发 127，故障工具首次读取过晚。E/fault.jsonl 记录实际角色配置 noNativeTools、commandOff、noDefaults 皆真，fault-final.json 已读一次、公开 130 一次并正常结束，工作区未变化。无新增误拦截，重连部分由 3.15 与 3.16 独立补验。PID 73288 已礼停。
  **禁止新增狗屎拦截**
- [x] 3.14 复验 3.3。在临时 Android 模拟器用授权的一次性启动配对入口和 CLI 同根验证可见结果、截图与回收。缺项具体说明。
  - Android 16 API 36，虚拟机 AliasQA、验收 APK B86194D8，mobile-connected.json 核心仅一台配对，mobile-index.png 显示 6 个同根会话。常规 Web 不允许手机定位，属于显式 opt-in，未发现误拦截，交由 2.15/3.17。已撤销并清理，见 mobile-clean.json。
  **禁止新增狗屎拦截**

- [x] 3.15 复验 3.13。此前识别过晚，补真实断线、自动重连与单次交付证据，保留未中断对照。
  - E/cut/fault.jsonl 身份确认，74684 退出 15，cut-look.json 保留 acp_job_failed 和 member_failed。确实发现错误阻断，另一轮的 136 不能抵消失败。经 1.22 纠正，3.16 同条件第一步已恢复并完成，故障原始记录保留。
  **禁止新增狗屎拦截**

- [x] 3.16 复验 3.15 真实 agy 启动期退出，检查断线、同一步恢复、唯一工具调用和交卷、群任务终态。
  - E/after/observed.log、fault.jsonl 和 audit.json。触发 137 的正式 agy 73940 托管时退出 15，81444 同步恢复同一成员，第一步 replied，公开 140 一次、读一次，失败步骤 0。整个任务和群链均 completed，文件不变，测试壳 81580 礼停，18473 已释放，未发现误拦截。截图 magpie-live/post-submit.png。
  **禁止新增狗屎拦截**

- [x] 3.17 复验 3.14。复用配对身份和隔离根，用 CLI 核实 Android 实际显示的群、单人会话、工具和图片，同组清理。
  - phone-audit.json 对照 6 个原会话 ID 与 phone-recover、phone-native、phone-mixed、phone-art、phone-bind-a、phone-bind-b.png。实际显示绑定结果、模板名、混合群、调用次数、工作交付、附件入口，92 的资源 ID 匹配。CLI 无预览点击、模板编辑、目标页及群设置定位，未冒充全部界面覆盖。未发现误拦截。
  **禁止新增狗屎拦截**

- [x] 3.18 复验 3.3 Android 瞬态。临时换任真实测试群，CLI 发一次只读请求、停止并截图，恢复原群主，清理模拟器。
  - 143 触发，phone-live.png 为 AgyPeer 响应中，phone-stop.png 为已结束。CLI 终态 cancelled，phone-reverted.json 群主恢复 AgyQA。手机已撤销，移动入口已关，虚拟机、独立 ADB、核心及转发停止，监听清零，保留用户原 ADB 49384。C 盘任务密钥与 E 盘磁盘、证书、临时构建均已清除，仅有空目录层级被自动审批拒绝删除。未发现误拦截。
  **禁止新增狗屎拦截**
- [x] 3.19 复验 3.3。Android 结束后在原根桌面重开同一任务，核对持久化取消、群主和文件并退出。
  - 同根 PC 32304 和 Android 的任务 mobile-stop-peer-1 及步骤 3321d10c-f848-4f57-82cb-a86cd091dc12-1 完全一致。CLI 留存 cancelled，回复数 0，群主恢复，工作区哈希不变。pc-stop.png 见到序号 143，手机的已结束瞬时标记未在桌面冷启动后保留。退出码 0，监听已释放，未发现误拦截。
  **禁止新增狗屎拦截**

## 工件历史

2026-12-14 首次编排。开发（含测试代码）、功能验证、真实验收分组，未把协议探测或本文编写计入完成数。

1.11 恢复失败绑定实施返工 448.218 秒，见 [台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214)。
## 2026-12-14 执行证据

分支 `feature/add-antigravity-external-agent`。本次 [V 证据目录](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence) 中的文件名见下表。主机端通过管理 CLI 使用 test 端口 18473，数据根 V/aliasagent-test-acp，工作区 V/workspace/live。主会话为 `d0f76f6d-2070-488f-ae88-005937f4c005`。命令输入为对应的 *-input.json，返回为同名 JSON。截图来自真实 Windows 桌面壳窗口。未提交截图、模型输出或个人目录到版本库。

| 范围 | 记录 | 实际结论 |
|---|---|---|
| 构建 | hashes-final.json、rebuild.log | 最终核心 EF511CAA57F9、管理 CLI DF7993750A76、壳 FE18EA15E7D3、sidecar 8647540D6D52、Web index 82CA69D15586 为 SHA-256 前缀。默认 VS 生成器问题仍在 |
| 2.2–2.4 | rust-final.log、frame-tests.log、frame-replay.log、cli-tests.log、passing-cases.txt | 167 核心通过，另加 2 项协议故障断言，5 项管理 CLI 和 1 项集成，去重 175 项。历史重放原测试助手假设每个帧都是 UI 事件，改用数据库实际助手消息数后通过 |
| 2.4 | vitest.log、svg-index.log | 图标工作副本 CRLF，git show HEAD 得到 LF，规范化后逐字节一致，单项用 Git 原始字节通过。宽度 390 和 1280 为组件环境，不代表双端现场 |
| 2.5 | targets、agy-catalog、registered-probe、init.txt、group-init.txt | 本地与显式两个目标各返回 8 个模型，真机使用 gemini-4-neon、low。探测创建空会话，CLI 自管历史可能留存 |
| 3.1 | history、live2、cancel3、agy-third、agy-read、read-ok.png | 首次原生工具名无效，第二次大小写和权限类别不符。移除错误注册，按结构化身份授权后，取消得到 cancelled，重发 read_file 成功，Violet-482 和 AGY-CHECK 正确，输入 7468，输出 705 |
| 3.1 | ping4、ping5、agy-resume、task-resume2、resume.png | 同根重启后续聊正确读回 BRAVO，read_image 在认领后成功，蓝黑与亮蓝图标识别正确，工作确认 done |
| 3.1–3.2 | agy-work、work-done.png、swapped.png、task-swapped | W8023e1bf-33c2-45ed-9204-ccb83e681aa1 认领后 write_file、run_command 成功，磁盘 result.txt 和命令均为 AGY-OK。交付后再写返回 execution_permission_required，denied.txt 不存在 |
| 3.2 | task-mixed1、task-mixed2、task-swapped、member-view | Codex 目录 12 项，点名后请求模型返回 HTTP 401。修正动态公告后同一群内两名 ACP 成员回复 LIME。AgyQA 换任即读对 PEAR 并指派原群主。外部上下文无占用环 |
| 3.2 | task-parallel-check、binding-pids、binding-task-a、binding-task-b | 同群两成员分别调用 get_current_time，前台按既有发言锁串行。两个独立会话并发 PID 14832、53280，用同名桥读取不同工作区同名文件，分别为 0bf7a1b4、59e3e007，均与磁盘匹配 |
| 3.3 | 依据 gui-parity.md 的 162 行 | 相关首启 W01–05、Provider P01–13、模板 T01–16、会话 S01–30、群 G01–33、过程及图片 V01–09。桌面窗口仅覆盖上述 CLI 操作和可见回读。编辑对话框、交互细节与 Android 未取证 |

Windows 实例通过 --exit-stdin 退出，进程退出码 0，18473 无监听，未见遗留 agy 或 AliasAgent 进程，临时角色文件 0。隔离数据及验收证据保留在 E 盘，清除探测用原始 CLI 日志。未切换主干，未提交或推送。


补记 2.2。interrupt.log 新增取消阶段及缓存失效测试各 1 项，前述阶段性 175 项加 2 项，最终 passing-cases.txt 合计 177 个独立 Rust 用例通过。中断阶段覆盖为受控业务管道，真实 CLI 另验 prompt 中止。2.3、3.1、3.2、3.3 保留待验。
补记前序阶段性停工与 1.12、现场修正，缺独立计时，待核实。已核实实施返工仍为 448.218 秒。[台账补记](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。

## 2026-12-14 本轮复核与未验项

复用原 1ce44a1-dev01 制品，V/evidence/after-scope.json 核对原 5 个 SHA-256 全部相符。功能侧 cases-aggregate.txt 合并历史与新增 2 个定向用例，179 个不同 Rust 用例通过。1.13、1.14 无正式逻辑变化。复查新增拦截的触发条件、放行影响与恢复路径，没有发现新的误拦截。

- 3.1 在本地请求 agy-read.json 取得真实正文、工具和计量，agy-work.json 为 completed，磁盘 result.txt 确认为 AGY-OK。CLI session.create 的 sessions.rs::create 固定创建单成员群，同 Codex。image-scope.json 的 imagesSupported=false 属于直接贴图配置，显式 read_image 已单验。该入口不能证明独立原生单聊，未取得应用网关生图或原生生图现场证据。
- 3.2 仅补缺项。桌面 PID 63036，core.ping PID 59820。roster-scope、view-owner-scope、native-scope、scope-end、scope-files 分别记录成员与目标、群主、group.send、group.task.get 及工作区。触发序号 75，成员与群主各一次 write_file 均被拒，回复序号 78、81，allowed.txt 与 denied.txt 都不存在。两人报告没有原生写入和命令，无法据此证明每种原生能力都隔离。2.7 的原生审批与断线是内存协议证据。Codex 真实模型失败为 401，app_server.rs:239、293–296、340 在 test 下使用独立 CODEX_HOME，filtered_environment 不继承密钥，未改登录或切日常根。registered.json 只有 AgyExplicit，无 HTTP 和生图网关。三方混合与真实进程断线未通过验收。
- 3.3 已有 adb 服务查询返回空设备列表。无可用同根配对设备，未配对、未部署、无手机截图。
- 3.4 第一次壳窗口为最小化，未采集无效图。礼停 63036 后核实端口释放，再开 PID 31788、核心回执 63832。scope-reopen-ping、scope-reopen-task 核对同根同 ID 完成，scope-reopen.png 为真实窗口 PrintWindow 只读截图，显示 ACP 实测、AgyQA 和此前 denied.txt 的授权拒绝。窗口可见区没有最新两次拒绝，不按这两条 GUI 通过。native/rpc.rs 的 workspace.show 仅接收 target 和 id，没有消息定位或时间线滚动参数，禁止用 UI 自动化替代。
- 两次壳 --exit-stdin 退出 0，18473 已释放，无残留 AliasAgent 或 agy、临时角色文件和用例目录。已核实并清理 R/tools/rg.exe 构建副本。保留 V 中的验收证据。分支不变，未提交。
- group.view 初次缺 memberId，核对帮助补正。无效操作 13.335 秒，含前述已核实施工返工共 461.553 秒，[同一台账条目](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。

### 2026-12-14 16:25 现场条件补正（3.1、3.2）

原隔离根只有 AgyExplicit，不能由此推断本机没有网关。应用户要求，通过同构建 AliasAgent 管理 CLI 在单独的 E 盘一次性 test 根核对本机 Magpie（127.0.0.1:3425）。壳 68672、核心 55972、端口 18474。core.ping 确认隔离根后，config.get 确认空配置，config.save 临时登记本机地址和非凭据占位值，provider.probe 返回 10 个对话模型、2 个生图模型，image_discovery_status=ready。config.get 回读 leihuo/qwen-image-3.0-pro 和 codex/gpt-image-2，与探测一致。仅查目录，未选择默认值、未发模型请求，不能证明生成成功或 Codex App Server 已认证。保留 3.1、3.2 待验。未改日常、开发和原验收配置。[脱敏回执](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-catalog.json)。壳退出 0，监听与临时数据根已释放。自动审批拒绝删除空的 E 盘父目录，复核目录内为 0 项。无新增产品拦截，未发现误拦截。

### Magpie 实际验收记录（V/evidence/magpie-live）
3.1 art-template、art-session、art-send、art-result、art-work、art-history。session.create 得到单成员群 2837abc3-9bb7-403a-8366-d0523215e52e。gemini-4-neon/low 使用 generate_image 调用 leihuo/qwen-image-3.0-pro 一次。第一次 group_work 缺 tasks 数组，自行修正后工作 W1179a6d1-f59f-4e7b-a1b2-f86a9c64af94 完成。公开消息 seq 92“纸船”给出 img_069946f8-8629-4f3a-9ca6-9eada74983d9。art-private、art-public 和 scale-reopen 的 generatedImage.read 与磁盘 SHA-256 均为 B4BB2BE4B9BED0287D43E02395D500E4732E3908546840D421B60B6BBE46EB8C，2048×2048 PNG，2233428 字节。3.5 scale-art.png 覆盖重开后的桌面实图；原群 scale-original.png 仅见 seq 78。
3.2 mixed-create、mixed-join、mixed-send、mixed-final。群 45fb95dd-5bdc-42de-81ca-d838da8ab85d。AgyLead 仅派给 DeepSeekQA，Magpie 的 leihuo/deepseek-v4.1-flash HTTP 200，seq 96 回答 ORBIT-761。两次路由 fallback=false，seq 98 结束，completed/all_passed，见 mixed-final.png。此项为两种真实运行器协作，尚不证明原生 Codex 参与。
3.6 复测 0.35 与 0.45 两张图 SHA-256 都是 B20A4716BA1BE77BE0C1D3EA24A81B3F45184F43F6D7D4EB3D3F5286C7901B0B。只见 78；均为退出码 0，无残留。3.7 只补缺失的 81。

### 2026-12-14 Magpie 补测结论

- 3.1 应用生图现场通过。[原图](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live/art-public.png)、[桌面回读](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live/scale-art.png)。单独测无应用工具模板 ACP-Native-Picture，正式入口 session.create 实际创建单成员群 0f40e4c6-c1b5-40b3-9962-ff951359efdd，native-art-1 的 seq 101 报告本会话未提供原生生图。无原生附件，见 native-art-result.json、native-art-history.json、native-art-result.png、image-counts.json。与 sessions.rs::create 及 acp_group.rs 的工具限制相符。未尝试在群中扩大权限，不泛化到其他 CLI 用法。原生生图导入、独立原生单聊和真实 Codex 对照仍待验。
- 3.2 [两种真实执行器的协作](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live/mixed-final.png)通过。CodexQA 仍为原混合群的成员 0e57a507-1d98-4c35-82d1-a97dd724cb4c。按 test 的 CODEX_HOME 在其专属目录调用 codex login status 返回 1、Not logged in。早先 401 的原条件未变，未重复请求。为本机网关设置模型地址并剔除继承密钥的组合启动命令遭自动审批拒绝（blocked by policy），实际均以标准测试配置启动，未复制凭据。三方实测仍缺正式 Codex 身份，实机断线受管理 CLI 能力限制，仅有受控 2.7 证据。
- 3.3 两次 adb devices -l 均无设备，未新配对、部署或切换日常根。3.4–3.7 的 Windows 如实取证，78 见 scale-original.png、81 见 narrow-original.png，view-audit.json 核实同根消息 ID。
- finish.json 记录 5 次桌面壳串行退出，监听和角色临时文件均清零，保留 E 盘测试根、新模板、MagpieLocal、图片与记录，原 AgyExplicit 回读不变。未发现新误拦截。截图衍生裁剪一次边界计算错误，已用实际尺寸修正。新增无效操作 0.900 秒，可核实合计 462.453 秒，[台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。

3.8 第一次现场：V/evidence/magpie-live/trio-*，群 d0f76f6d-2070-488f-ae88-005937f4c005、clientSendId=trio-login-1，首触发 102、group.chain 当前触发 115。路由一次准确选中 2 人。Codex 0.165.0 / gpt-6.1-terra 已登录，读对甲码，read_file 与 group_react 分别被 Codex 本地审批拒 1 和 5 次；纠正耗尽。DeepSeek 回复正确，其他人未发言。Codex 失败只留私有记录，原步骤可重试。三份工作区文件未变化，壳 39172 已退，18473 已释放。问题在主干既有启动参数，用户同意增加兼容修复。

2.9 初次 cargo test 误放多个筛选参数，未启动测试，调整到 -- 后完成。补计无效操作 0.800 秒，当前变更可核实共 463.253 秒。[台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)

### 2026-12-14 兼容修正验收补记

- 工件历史。按用户确认把 1.15 的逐工具审批与权限边界补到 external-harness-agent 的 Codex 规范，保留首次 3.8 失败记录。新增 3.10 验证恢复调用和 3.11 补齐界面取证。与基线和实际调用者对照后，本次修复不增加阻断条件。2.9 汇总 cases-aggregate.txt 与 approval-focused.log，跨阶段去重 181 项 Rust 测试通过，新核心只跑 6 项直接相关测试。
- 3.1 对照已补。Antigravity 的 agy-read 与本次 Codex 两轮均可通过桥调用工具、读取同一工作区并提交群消息。入口 session.create 只能创建单成员群，原生生图无附件，不能以已成功的应用网关生图证明原生交付，仍部分待验。
- 3.2 真实三方同群已分别完成工作，原派工 102 与补交 116 为不同任务。新建及续聊工具桥均通过，受控 2.7 断线通过。管理 CLI 无真实进程投递前断线注入入口，真实群环境只暴露桥工具，不能将群成员自述当成原生越权验证，保留缺口。3.3 无同根配对设备，仍待验。
- 只读截图和回执位于 V/evidence/magpie-live。原始公开回复见 [118](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live/retry-result.png)、[121](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live/retry-completed.png)、[124](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live/reopen-result.png)。核对原始 CLI 任务、线程和文件后未发现误拦截。
3.12 补记。未先核实历史单聊迁移即请求用户确认，已纠正，起止待核实，不计未经证实的时长。[台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。
1.19 临时启动包构建误插入，修订及复核计 1.100 秒，可核实合计 464.353 秒。[台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。
1.20–1.23 返工。识别延迟 52.267 秒、遗漏首帧退出 106.175 秒，共 158.442 秒，累计 622.795 秒。[台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。

### 2026-12-14 现场补证与验收边界

本次勾选表示完成任务要求的现场操作、核对和缺口登记。不能据此宣称所有原生能力和全部页面均已验证。证据根 [E](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/android-live) 与 [Windows 截图](E:/AliasAgentChecks/add-antigravity-external-agent/1ce44a1-dev01/evidence/magpie-live)。脚本副本 E/scripts，临时执行目录 A 不保留构建产物。历史表按当时实际结果保留，以下为最新结论。

| 范围 | 核对结果 | 证据 |
| --- | --- | --- |
| 3.1 图片来源 | 92 的应用图片 ID 与回读字节匹配，101 原生路径无生图工具，未获原生图片，未证明原生交付 | scope-verified.json、phone-art.png、phone-native.png |
| 3.2 群授权 | 现场角色不暴露原生命令与编辑。桥端工作认领前、认领中和交付后分别有拒绝、成功、再拒绝证据。原生请求拒绝为受控协议测试，未在真实群中放开原生写入 | fault.jsonl、fault-final.json、历史工作板与 2.7 |
| 3.2 启动异常 | 133 首步 acp_job_failed，整轮失败。修复后 137 实际托管期退出 15，原步骤接续，读一次且仅一次公开 140，群链完成 | cut/cut-look.json、after/observed.log、after/audit.json、magpie-live/post-submit.png |
| 3.3 P、T 目标与模板 | CLI 回读本地和已登记目标、模板，实际 Android 单人会话显示当前模板。没有目标和模板编辑页定位，未验对话框 | phone-templates.json、phone-bind-a.png、phone-bind-b.png |
| 3.3 S、G、V | mobile-index 列出的六个资源均按原 ID 核对。71 与 74 两个工作区的输出不同，98 混合派工、140 恢复、92 的工作记录和图片附件入口均可见。未操作图片预览、群设置、触控和相机，不声称实物机或公网覆盖 | phone-audit.json、phone-mixed.png、phone-recover.png、phone-art.png |
| 3.3 停止与恢复 | 143 换任后 AgyPeer 响应中，取消后已结束。电脑重开同一发送 ID 和步骤，仍为 cancelled，消息在，手机短时状态标记未在桌面重开时显示。原群主已恢复，三个文件未改 | phone-live.png、phone-stop.png、pc-audit.json、magpie-live/pc-stop.png |
| 清理与构建 | APK B86194D8、移动核心 9D8C64EA，配对模式 Web DAAFD717。桌面 E0F4C4B4 配 Web 82CA69D1。跨批次 Rust 去重 182 项，最后一版定向 4 项。测试设备撤销，入口关闭，独立 ADB 与模拟器已退出。自动审批拒绝递归删除和清空目录，已分文件核实后清理。E 盘五个临时目录树内合计 0 个文件，C 盘新产生的两份 ADB 文件已核对清除 | fix-hashes.json、hashes.json、web-hashes.json、ready-modules.json、final-cases.txt、mobile-disabled.json、final-clean.json |

所有新增失败、取消和权限路径均对照实际调用者。1.22 修复首帧进程退出误拦截，3.16 实机通过。补测未新增产品拦截，未发现残留误拦截。移动导航构建、配套 DLL、临时身份清理与脚本修正累计追加 54.636 秒，本变更可核实合计 677.431 秒。[台账](G:/Docs/Codex-浪费时间台账.md#aliasagent-acp-1214-followup)。
