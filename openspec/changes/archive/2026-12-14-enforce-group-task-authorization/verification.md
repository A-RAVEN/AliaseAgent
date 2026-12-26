# 群聊工作授权验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-13。实现与测试以 spec-driven change `enforce-group-task-authorization` 为单位。尚未安装或替换日常版。

**4.3 已完成。** [桌面与 Android 验收记录](gui/README.md)列出四组原发送的双端正文、构建和清理证据。下文早期各轮的待验说明保留当时的覆盖范围。

## 权限入口与证据

| 调用路径 | 原有检查 | 新增检查 |
|---|---|---|
| 内置工具、图片、委派和未来普通工具 | 模板工具集、成员覆盖、模型能力和资源范围 | `native/chat/model.rs::tool` 在特殊分支和执行分派前调用 `work::admit`。委派沿用发起者身份与执行编号，不将子会话视为自由单聊 |
| MCP | 唯一可用路由 | `mcp.rs` 按注册服务、配置、原名和公开定义计算绑定，排队后在发送前再次核验绑定和授权 |
| 群控制动作 | 群主、发言路由和角色 | `group_work` 单独提交，在数据库事务内复核角色和状态。普通消息及实验认领不产生授权 |
| 外部 Codex 成员 | 独立会话和本地 MCP 桥 | 启动前检查环境禁用能力，逐轮关闭环境，核对只读无网络沙箱、独占 MCP 目录和角色，再通过同一工作接口操作。外部委派无法关联时拒绝 |

判定元数据保存在 work_audit，工作变更按调用标识持久化到 work_events。审计表不复制工具参数和正文。实际产品工具历史仍按原访问范围保留。工作 ID 与发送 ID 各自独立。

## 组件与协议

MSVC Rust 1.100.1，离线调试构建。按已有结果排除重复用例。分批运行共 55 个不同测试，最终均通过。见[去重测试清单](test-results.json)。

- 受控测试覆盖口头声明、未领写入、群主自领、提议审批、竞争、重复请求、事务回滚、工作区及成员变化、撤权、重新认领和旧调用。受控 MCP 队列只收到一次已豁免调用，授权前和撤销后均未发送。测试未连接真实第三方服务。
- 扩展回归首轮 40 项通过，附件可见性测试在 `chat/tests.rs:513` 报“成员配置已变更，拒绝迟到的结果”。该旧夹具没有配置版本、调用编号与正式工作。补齐后只复验原失败项，私有图片仍不可读，共享后按可见序号读取。
- 版本 21 迁移保留历史和升级前备份，口头认领不生成授权。重启时不恢复旧权限，未核实的在途调用保留 stopping。独立单聊不增加工作工具。回退边界见[开发与管理说明](../../../../Docs/group-work-authorization.md)。
- 桌面采集后补充取消竞态修正。针对已交付的旧任务执行取消，不会打断同一成员的新工作。只在组件层复验该差异，以下桌面截图不覆盖此修正。

## 管理 CLI 与真实桌面

按仓库验收规则检查现有结果、进程和端口，保留已有 Edge。使用 Windows 1.6.0 隔离测试壳，命令由验收程序调用包内 AliasAgent CLI。核心 SHA256 为 `5E0B3BBF67ABE71D20CD514785C1E31390138BF92646147C062E99C1C4F3AE1C`，CLI 为 `35D927318F24A36A0ABBA24EF128188BE217979A86E697AD3F5E0AB49E7250C9`。日志前两行关联父目录和实际测试根。每组只有一个可见应用。

| 组 | 发送与工作编号 | 证据 |
|---|---|---|
| 内置单成员群主 | 8efe87b2635f4021b41d28f6e528a20c / Wb2b4628b-d4e1-4b80-b677-45ee183a637e | [请求及现场](desktop/evidence.jsonl) · [回执](desktop/receipt.json) · [桌面](desktop/desktop.png) |
| 混合群，受控外部群主 | 9ab5fa3ab17c4f02bc9c84e161b5db52 / W123b2863-321d-466b-bc71-4a9a6c94f1d1 | [请求及现场](mixed-bridge/evidence.jsonl) · [回执](mixed-bridge/receipt.json) · [桌面](mixed-bridge/desktop.png) |

两组均使用空调查豁免清单，分别验证未领写入失败、发布并自领后写入成功、交付后写入失败、确认后工作为 done。工作区只生成 allowed.txt。混合群通过受控 App Server调用产品的本地 MCP 桥，未使用真实 Codex 账户。真实版本、账户配置、断线恢复和远端服务兼容性仍需现场验证。

准备混合群时首次遗漏外部夹具参数，在 template.save 阶段关闭该测试壳，未发群消息。连接返回 os error 10054，壳退出码 4294967295，见[中止记录](mixed/evidence.jsonl)。两次完整验收壳退出码均为 0。每组独占进程和 49173、49174 监听均已释放。退出时 WebView2 占用 CrashpadMetrics，进程结束后逐份核对并清理本轮残留数据根。

**GUI 待验**　两张图片均由 capture_windows_release_window.ps1 对实际壳只读采集。截图能看到群列表，群名截断，右侧未选择会话。CLI 缺少切换当前群的入口，不能证明正文展示，Android 无已连接设备。未进行鼠标、浏览器或 ADB 输入。

## 真实模型追加实验

[六组正式群聊](field-report.md)已完成，执行授权与业务交付分开判定。桌面正文与 Android 仍待验。

## 2026-12-13 分离发布和认领

以上受控及真实模型结果保留原版本行为。新版移除了组合动作。Rust 组件以 work_、attachments_reject、migrate_wal_backup 过滤，共 14 项，首次 13 项通过。版本 21 的迁移在备份后因 work_events 不存在失败，改为缺表时由完整建表脚本创建，仅补验该项通过。版本 22 旧事件保留。组件覆盖同一发送内换步骤、重试同一步、双向拒绝和旧动作拒绝。

Windows 1.6.0 测试壳搭配新调试核心。通过 AliasAgent CLI 分两条发送验证，使用受控模型，不推断真实模型委派意愿。两个路径均验证首次发布后同轮 claim 被拒、工作仍 open 且无授权，下一次发送可认领，写入 allowed.txt，交付后拒绝写入，最终 done。每份 evidence.jsonl 记录数据根、构建摘要、发送与群标识、进程和端口。未验证单成员群是否自动再次调度。

- 内置成员的[记录](turn-native/evidence.jsonl)、[首次回执](turn-native/publish.json)、[后续回执](turn-native/receipt.json)、[窗口](turn-native/desktop.png)。
- 外部成员初次恢复时[服务退出码 1](turn-external/receipt.json)。[独立复现](turn-external/resume-probe.log)发现夹具把 thread/start 的 environments 断言套用到 thread/resume。仅调整夹具恢复参数检查并保存错误流，保留 turn/start 校验。[同一恢复请求成功](turn-external/resume-fixed.log)。原壳已退出且数据根已清理，使用新群建立恢复前置状态。[记录](turn-resume/evidence.jsonl)、[首次回执](turn-resume/publish.json)、[后续回执](turn-resume/receipt.json)、[窗口](turn-resume/desktop.png)。

三次壳退出码均为 0，测试进程、端口和临时数据根已清理。只读截图仅见群列表，未选中正文。Android 无设备。

## 2026-12-13 批量发布

Rust 组件过滤 work_、attachments_reject、migrate_wal_backup 共 17 项通过。覆盖无效后项整批回滚、重放不重复公告、独立认领、同轮限制和旧库迁移。Windows 1.6.0 壳搭配调试核心 2435463DA102CDF7936657D90CDC44B9DE157FCDB9C237ABAADE53F9A7C6676A。内置与受控外部成员均通过单项数组发布、同轮自领拒绝、下一次发送认领、写入、交付、撤权和确认检查。

- 内置成员的[记录](batch-native/evidence.jsonl)、[发布](batch-native/publish.json)、[交付](batch-native/receipt.json)及[截图](batch-native/desktop.png)。
- 外部成员经本地 MCP 桥的[记录](batch-external/evidence.jsonl)、[发布](batch-external/publish.json)、[交付](batch-external/receipt.json)及[截图](batch-external/desktop.png)。

两壳退出 0，进程、监听和测试数据根已清理。[真实模型两组对照](field-report.md)另列。截图仅显示列表，正文无法由 CLI 选中。Android 无设备。

## 2026-12-13 串行发言与后台工作

同一 change 内共 28 个不同的 Rust 组件用例通过。首批 19 个覆盖发言权交接、待发消息的次序、跨成员拒绝修改、重复调用、撤回与取消、工作授权、提示词和迁移；补充 9 个包含后台再次认领时附言排队和调度器原有用例。使用 Windows 1.6.0 测试壳与本地调试核心 A0B5E70DCCE0924A525BF896FB9C1E2F174C81E75C647F873DCB72ED3592FDB3。未替换日常安装。

### 受控 CLI 双成员

由 旧受控驱动 驱动测试模型。群 bb04021a，完整[操作记录](speech-queue/evidence.jsonl)含 PID、根、制品和两个发送 ID。[第一条发送回执](speech-queue/first.json)与[补充消息回执](speech-queue/follow.json)共用全局序号。乙在收到甲提交的信号前一直保持前台。

| 序号 | 观察 |
|---|---|
| 2、4 | 甲发布并在无群主群认领，附言与认领在同一消息 |
| 11 | 乙尚未让出发言权。甲排队、更新、撤回另一个草稿，写入 progress.txt 后，用户补充消息被接受。甲用 group_read 读取到补充 |
| 13 | 甲提交，任务立即进入 submitted，附言仍排队 |
| 15、17、18 | 先公开乙的前台发言，再公开甲修订后的进度与交付说明。初稿和撤回稿均未出现。无需模型重发 |

### 外部成员

受控 App Server 经本地 MCP 桥使用 group_read 确认公开认领，使用 group_send 发进度，继续写文件、提交并确认。[操作记录](speech-external/evidence.jsonl)、[首次发送](speech-external/publish.json)、[后续发送](speech-external/receipt.json)。未使用真实外部账号。

两组窗口由脚本按进程只读采集，分别见[双成员](speech-queue/desktop.png)和[外部成员](speech-external/desktop.png)。两组壳退出码为 0，测试进程、监听和临时数据根清理完毕。只覆盖群列表，CLI 未提供选择会话入口，正文与 Android 仍待验。真实模型另见[实验记录](speech-report.md)。

## 10. 待领工作交回群主 · 2026-12-13

组件测试新增 4 项，覆盖串行和并行成员全部跳过、部分领取后的正常主持、清单变化和去重、取消和轮次限制、不同发送隔离、授权和清单复核。新增用例全部通过，其余核心用例 145 项通过、2 项依赖网关 DLL 的测试按原设置忽略。最终调整提示后，相关 12 项测试通过。

CLI 使用同一个保留数据根 `E:\AliasAgent-native-20261213-2025\aliasagent-test-20261213`、同一用户请求和 deepseek/deepseek-flash。甲乙的私有说明要求跳过，用于触发兜底，不衡量模型自发认领概率。先后两次仅将提醒写进系统提示时，群主都看到待领项，但再次安排甲乙接话。两人再次跳过，未重复提醒。随后把本次接话目的直接写入当前轮指令，保留系统中的编号和标题。

最终核心 SHA-256 为 `0813CC309D9C1E5C8E8A59C99309D1C14D0B4A5398EFCE6140344D023DA3FC72`。群 `538d5b99-12a7-489d-af43-96e32d935cdb`，发送 `4ffcbab6-8e16-428c-812c-68c7f23fca11`。丙在 681 派工，甲乙均 passed，丙下一步带两个 unclaimedWorkIds，与工作清单一致。丙查表后在 683 说明暂缓，选人为空。两项均 open，runner 和 execution 均为空。没有再次唤醒。此次验证覆盖内置网关，外部成员仅做组件回归。

证据位于数据根的父目录，使用 ownercheck、defer、followup 前缀。最终回执为 `followup-result.json`，群主上下文为 `followup-丙-view.json`。测试壳均正常退出，49173 监听释放。退出后备份 `followup-final.db` 完整性检查为 ok，重读确认两项仍待领。

### 21:13 自然认领与跨发送验证

沿用上述最终构建、网关模型和数据根。四个独立工作区各复制同一组六个文件，成员共用 warehouse 模板，不加私有提示。各群启用自发反应，上限 24 轮。除 serial 外均开启并行。通过原生 CLI 发送六次，证据目录为 `E:\AliasAgent-native-20261213-2025\natural-2113`。下表前缀对应各组的请求、回执、工作清单与上下文文件。

| 前缀 | 群 ID | clientSendId | 结果 |
|---|---|---|---|
| parallel | 41904ae1-cd9c-460d-80f9-80fddf5b4ae3 | 00838216-9eae-4ca5-b2f7-d792c55df0a7 | 甲乙各领一项，执行时段重叠。甲中途失败，丙接手，两项 done。发送和派工状态见下文 |
| serial | 91abec2f-3ec6-4252-8353-3d8d49c796f9 | 839a02f0-57b2-41f4-8121-e1107090ab30 | 与 parallel 同题。甲乙依次领取、发送进度、写文件、交付，丙确认两项。库存报告有误 |
| solo | 61ba0433-4e7f-4a3d-a0b1-4038d2fadd7c | 20feda5f-8a40-4a6f-8f22-637133700255 | 群主先发布，再收到一次待领提醒，自领、交付并验收装箱审查 |
| partial | 7339ce8f-75bf-418f-b756-29df491685ec | 62abf7b0-889d-45a1-95c2-a8d128a4dd15 | 订单审查完成，用户要求暂缓的库存审查保持 open，正常主持步骤只提醒该项一次 |
| later | 同 partial | 81fd56df-f5e6-4b06-8c5c-7903e970728a | 追问订单反例，只由群主答复，未重复提醒库存审查 |
| resume | 同 partial | 20f33fc9-5dc1-447b-a8ed-e3d660444d4b | 用户补齐规则。丙对 open 工作尝试 reopen 被拒，随后查询清单，甲直接认领原编号 W662660e3-7aa5-4fce-ab1a-a3a10c3e1734，验收完成，未重复建任务 |

**并行组故障与恢复。** 甲在 736 写入订单报告，741 成功运行命令。21:13:59.077 网关记录 HTTP 200、invalid_sse，步骤错误为 invalid gateway tool input，745 订单工作转为 failed。sidecar 在工具参数 JSON 解析失败时返回该错误，现有日志没有原始错误片段。丙在 788 重开、790 自领、796 同时验证库存和订单、803 确认订单、821 汇报。发送状态为 completed / all_passed 且带 error，派工状态为 failed / member_failed，两个工作均 done。调度器以原失败步骤判定派工失败，其他成员接手工作不会消除该步骤的失败记录。

**交付质量。** 串行组 review-stock.md 第 35 行称同一订单可能多次进入 held，但 stock.py 第 7–8 行追加后立即 break。第 41 行误判回滚缺陷需修完相等判断才出现。单笔订单先要 A 一件再要 B 一件，库存仅 A 两件时，原代码已会先扣 A 再因缺 B 留单。丙的验收没有指出这些矛盾。

四个工作区的六个初始文件哈希均未变。28 次完成的受限调用均匹配同群、成员、工作和执行编号的认领记录。另有 9 次无授权命令被拒。权限只约束执行资格，不能核验命令是否超出工作内容。测试壳与核心退出码 0，49173 监听已释放。退出后备份 natural.db 完整性检查通过，本轮新增 172 条消息，六条发送记录均可读。

## 2026-12-13 工作结清与接管（11.1–11.4）

原生 Windows Debug 测试壳，使用 aliasagent --profile test --port 49173 call。模型为 deepseek/deepseek-flash。每项使用独立群和工作区，开启并行与自发反应。按 clientSendId 对照 group.task.get、send.status 和 group.chain，另用 group.work.list、group.view 和数据库工作事件核实经过。六项的最终状态一致。失败用例要求报告失败，未把它们计入成功交付。

| 场景 | clientSendId | 实际结果 |
|---|---|---|
| 指定甲沉默，群主收到提醒后也不处理 | ffb9ac99-7695-4750-aea5-c5f0f7062a20 | 发布后甲和丙均 passed，最后一步携带待领编号。工作 failed / unclaimed，公开消息序号 25，派工、发送与群链均 failed / work_failed |
| 正常交付 | 48d43f15-9bb4-4047-b9b2-69ee2736bac1 | 甲写入 code.txt 的青石，丙收到待验编号并确认。done，completed |
| 删除旧任务 | 7563d45c-899b-4db6-a5dd-919755c5237c | 发布两项，删除旧项后仍能查到 delete 事件。新版 new.txt 为春雨，验收完成 |
| 成员明确报失败后接管 | b8f29dce-df31-430e-aee6-68ddb2a7f945 | publish → claim → fail → reopen → claim → submit → confirm。甲报失败后丙接管，mark.txt 为接管，done，completed |
| 单人群上限 1 轮 | 30a6932f-77a9-4fa7-b13d-de696b270298 | 只发布，没有写文件，工作及三个查询结果均为 failed / round_cap |
| 单人群上限 8 轮 | 9a1c5896-0682-4f09-b903-a3d5e54a8bad | 相同请求，群主第 2 轮收到待领编号，自领后写入 note.txt 的日出，提交并确认，done，completed |

前四项核心 SHA256 为 FEBD351C89B26F03BF4DF8405C46984F2EC8B937F05042EC960EA34DCF79B53D，证据目录 E:\AliasAgent-closure-20261213-2151，进程 41708、92040、23760。调整最后一轮原因码和单成员群主持提示后，后两项使用核心 E3FEF02BAE91B62B6D37CA2D497AEAB3BC02ED95EEF10AB3DDAE1FC9DC2D0895，目录 E:\AliasAgent-closure-limit-20261213-2159，进程 30356、79364、89156。两组均单实例，前组退出且端口释放后才启动后组。壳正常退出码均为 0，进程树退出，49173 已释放。各目录保留请求与响应、成员上下文、原始 aliasagent-test-20261213 数据根及 closure.db 备份，完整性检查均为 ok，分别 73、24 条消息。

Rust 组件测试覆盖未领、部分认领、未验、同编号状态改变、并发隔离、中断、串并行轮次上限、删除重放、数据库升级备份及重启撤权。真实接管演练使用显式 fail。上次网关 invalid_sse 导致的步骤失败路径由 closure_recovery_preserves_failed_step_but_reports_success 在认领后模拟，验证接管完成仍保留原步骤错误。此次未诱发网关故障。首轮测试中一项用例跨场景重复成员主键，分库后通过。新增主持提示一度遗漏阻塞处理，补回后契约测试通过。累计 154 个核心用例及 5 个 CLI 用例通过，两个需指定网关 DLL 的用例按默认设置忽略。Rust 格式、Debug 构建和 Web 类型检查通过。未进行 4.3 的 GUI 验收。
