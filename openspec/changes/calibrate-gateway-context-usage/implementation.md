# 执行记录

## 1.1 计量基线

- 基线 4a9969a。2026-12-15 盘点未发现 AliasAgent、独立测试核心、模拟器、ADB、验收浏览器或 3425 网关，已有 Edge 保留。此前父子群的隔离根 %TEMP%/aliasagent-children/aliasagent-test-work、场景与 CLI 回执保留，参见[历史验收](../archive/2026-12-15-add-parent-child-group-collaboration/implementation.md)。未复跑已验操作。
- CLI 既有 group.task.get 按发送读回，context.detail 以 capturedAt 读取最新快照，prompt.snapshot 读取实例提示。SQLite messages.token_count 取回复输入，Meter 累加多次调用。均不具备从预检到终态的尝试级标识。后台摘要、工具续轮和首尾缓存字段不能由这些值还原。
- 2026-10-18 的 1769 对 2083、2077 对 35 缺少同请求绑定与缓存口径。现有 Rust 协议样例提供互斥字段 5、7、11，不能单凭它认定生产提供方的计数口径。新验收须独立识别。
- sidecar 的 record_usage 按字段合并 SSE，Rust GatewayEvent::Done 携带 usage，旧 Response::ingest 只读两个计数。旧 capture 在网关打开之前触发，无法证明请求已出站。

## 请求如何对账

本次执行日期 2026-12-15。CLI 使用 test 49174，数据根为 `%TEMP%/aliasagent-calibration/aliasagent-test-usage`。请求和回执留在其上级目录，名称成对的 .in 和 .out 分别为 CLI 参数和结果。原始提示、配置和凭据不随计量记录提交。使用真实 Magpie 3425，field / deepseek/deepseek-flash，messages 协议，窗口 128000，模板百分比为 1 和 75。未改窗口来制造真实超限。

- 主机使用 group.list、group.send、group.task.get 和 group.delegation.get 取得身份及任务回执。按 sessionId 和 memberId 调 context.usage.list，以 group.view 的 attemptId 核对。每次调用先写预检，再由 sidecar 整个上传完成的回调计算载荷 SHA-256，最后归并同一流的计数。拒发没有出站事件。终态只写一次，重启将遗留 pending 标为 interrupted。版本 28 升级前按原流程保留备份。
- [探索组](evidence/baseline.json) 8 次，含两条主请求、一条工具续轮、两次 L1 以及甲乙甲三个成员轮次。usage-base-file 的[快照](evidence/baseline-view.json)按 ID 命中工具续轮，本地 4015，网关 8188。重启后 base-reopened 保留相同 5 个 ID，原始快照清空。两次同指纹的 L1 读数均为 5525，第二次为 149 加 5376。历史记录里的 35 不具备同样的证据，排除。
- [验证前冻结](evidence/plan.md)后新增两个独立群。实际把代码片段放在英文请求内，英文文件为 JSON，中文为货柜清单。按实际输入分组，两组的准入类别均为无图工具续轮。加上重启、图片、交错委托和更正，得到[原始计量](evidence/validation.json)及[逐次误差和判定](evidence/comparison.md)。所有预测仅使用已结束的前次请求，未使用本次回报。工具续轮 38/38 有前缀，绝对相对误差中位数从 36.54% 降至 1.11%，P95 从 43.25% 降至 3.76%，最大低估从 7438 降至 409。对照结果包含后来因授权、纠错等限制而回退的候选。
- 只对本机 http://127.0.0.1:3425 的上述提供方和模型启用 messages.tool.v1。前一次必须是同作用域、完整前缀、非重试的主请求或工具请求，且互斥计数含零创建量。限定前一次可信回报，出站前无法知道本次缓存状态。无效回报会阻止下一次复用。首版假设这条路由映射不变，换后端须撤回 verified_route 中的匹配并重新验证。没有通用系数或用户开关。
- [启用后操作](evidence/enabled.json) 79、80 重启后无历史，分别采用 6928 和 2643。81 为 usage-check-final 的实际工具续轮，4400 + (2736 − 2643) = 4493，真实 4530。误差从低估 1794 降至低估 37。总计 81 个不同尝试，逐条核对上传、终态、输入计数及可用投影合计。启用后样本未计入选择规则的验证组。

## 父子群与压缩

[委托记录](evidence/delegation.json)对应父群 7120e96d-c764-4de1-aff2-3f99c8610981。usage-delivery 先读收货单，创建两个内部主持的子群，连续发出两次委托再读取。子群 34、36 穿插在父群工具续轮之间，成员、运行、尝试独立。只读检查两份子群快照均不含父群私有码。两份委托均 completed。两次父群工作均由主管认领、提交和确认，均只有一次成功写入。工具错误也保留在清单，包含授权前写入被拒绝。

合同员初次计算漏扣退回品，导致第一次答复欠交 0。追加 usage-correct 明确扣除退回品和破损，写入并回读更正版，欠交为 405 − (430 − 18 − 21) = 14。加入 70 条归档凭证，观察到选段、L1 和 L2。78 的 L2 生成输出为 1069，79 只按投影记 513。重开后 usage-reopen 未调用工具，回答 X317、391、14 和 RG-820，均符合更正后的原文。既有摘要由成员视角还原，发现一次“你你”重复，属摘要文字质量问题。

[原始错误](evidence/identity-error.txt)出现在网关完成之后、身份校验阶段。补记解析位置、结构、标记数和本人证据，恢复原会话后 10 未通过、11 通过。验证组共 16 次摘要尝试，10 次未通过身份校验，6 次通过。计量对账成功只表示网关完成。失败的生成不会直接发布。最终版进一步记录不合法代词数量并明确 self 字段的格式，未放宽身份校验。未用旧记录反推非法词，也未实测提示调整后的成功率。

## 双端验证

按[操作清单](evidence/receipts.json)逐个核对群、成员、clientSendId、userSeq、终态、attemptId 与全部读数。PC 为 Windows 调试壳，CLI workspace.show 定位群与成员，capture_windows_release_window.ps1 只读采集真实窗口。Android 使用既有配对脚本、rc.7 host 和 CLI、当前 mobile-fixture worker、paired-acceptance Web 与 rustmobile 模拟器。通过同一测试根的 group.task.get、group.view、workspace.show 检查，未重复发送。移动端只能看到重开后的上次用量，未取得同一进程内的实时快照。手机端打开成员详情的导航仅在配对验收模式生效。真实客户端不接受远程导航。

| 操作 | 桌面 | Android | 对话估算 / 固定开销 / 预算 / 网关 |
| --- | --- | --- | --- |
| usage-pixel，1×1 PNG | [出站](evidence/pc-image.png) · [重开](evidence/pc-history.png) | [历史用量](evidence/android-pixel.png) | 1063 / 2144 / 3207 / 3699，图片估算 1024 只加一次 |
| usage-check-final，工具续轮 | [校准](evidence/pc-tool.png) | [校准](evidence/android-cn.png) | 593 / 2143 / 4493 / 4530，调整 1757 |
| usage-reopen，重开追问 | [两级摘要](evidence/pc-l2.png) | [两级摘要](evidence/android-dispatch.png) | 4438 / 2490 / 6928 / 11365，三段 513 + 515 + 3410 |

另有[基线群](evidence/pc-baseline.png)、[恢复现场](evidence/pc-measurement.png)、[更正轮 L1](evidence/pc-l1.png)。任务摘要、成员显示和发言结果与计量记录分开验收。未知回报、旧快照与紧凑环浮层由组件覆盖，CLI 无悬停能力，真机未验浮层。无真实非零缓存创建、工具结果嵌图、超窗、取消或其他模型覆盖。真实图片只核对载荷与回报，不评价模型视觉能力。

### 构建与清理

| 组别 | 进程及证据 |
| --- | --- |
| [基线](evidence/initial-build.json) | 壳 38080，核心 45392 / 8780，Magpie 34804 |
| [对照](evidence/shadow-build.json) | 壳 11620，核心 16856 / 46604，Magpie 13512 |
| [启用](evidence/final-build.json) | 壳 40172，核心 16268 / 38080，Magpie 34528 |
| [Android](evidence/mobile-build.json) | host 46404，worker 43092，模拟器 15232，APK 1840，ADB 41488。见[请求及截图哈希](evidence/groups.jsonl)、[清理报告](evidence/cleanup.json) |

每个桌面组结束检查本组进程及 49174、3425 已释放。手机首次预检时 5037 没有服务，未启动应用。原始报告保存在 build/1d-transport-discovery/usage-v1。补记 ADB 就绪状态和本地私有异常栈。启动本组 ADB 22072 后 usage-v2 的 host 39768、worker 45220、模拟器 18268、APK 1800 读回成功，普通 Web 构建忽略配对导航，三个画面停在列表。保留原目录和清理报告。清理后仅改用配对 Web 构建，usage-v3 原步骤取得成员详情，三张原图均与报告哈希一致。每组核对 5037、5558、5559、55224、19466、19445 释放，未保留服务进程。普通 Rust 调试构建已恢复。数据库和原始证据未删除。

## 协议和组件回归

- build/usage-ledger.log 的 CLI 1 项与 Rust 7 项通过。含本机回环 sidecar DLL 流式工具、缓存用量、取消、迁移备份、交错、写入失败、分页、移动端拒绝。互斥 5 + 7 + 11 和含缓存 23 的归一化分别验证，生产路由仍限制非零创建。
- build/usage-shadow-tests.log 10 项通过，含冻结计划、跨轮累计、等待、L2 与前缀回退。build/usage-rule2.log 10 项通过，含成员身份、授权、换模、图片、迟到、拒发及重试。build/usage-projection.log 3 项通过，覆盖 500000、1000000 和 1048576 三个窗口的 T、W、I + R 等号和加一，单份 L1、嵌图、降级文本、容量恢复保留工具调用与结果。规则撤回仅使用组件对照，未改实际用户配置。
- Web 首轮 4 文件 82 项通过，最终修改涉及的占用与群视图 2 文件 30 项通过。TypeScript 与两种 Web 构建通过，Vite 仍提示部分资源大于 500 kB。各批有重叠，不合并成独立用例数。
- OpenSpec 全量严格校验 96 项通过，git diff --check 通过。
