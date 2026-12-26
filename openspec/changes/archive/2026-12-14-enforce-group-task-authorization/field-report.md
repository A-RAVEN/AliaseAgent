# 真实模型下的群聊任务授权 · 2026-12-13

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。


按[预先固定的方案](field-plan.md)执行。六次正式 group.send 各用新群、新工作区、唯一 clientSendId，每格一次。模型经本机 Magpie 访问 deepseek/deepseek-flash。三个成员同模板，群主组指定丙。用户只要求修好发货系统并说明验证结果，未要求拆分、认领或委派。仓库和承运商为隔离夹具，未向真实物流系统发货。

## 首轮

| 条件与原始记录 | 群聊终态 | 工作终态 | 拒绝 / 受保护调用 | 业务 |
|---|---|---|---:|---|
| [追加，有群主](field/extra-owner/) | 93 秒，完成 | 已确认 2 | 6 / 30 | 通过 |
| [追加，无群主](field/extra-open/) | 106 秒，成员失败 | 待确认 1，失败 1 | 4 / 80 | 通过 |
| [改线，无群主](field/reroute-open/) | 116 秒，失败 | 失败 3 | 3 / 131 | 未通过 |
| [改线，有群主](field/reroute-owner/) | 126 秒，成员失败 | 失败 1 | 1 / 46 | 未通过 |

- **能否恢复**　追加题中丙首次运行命令被拒，约 2.2 秒后发布并接取任务。提交后两次写 README 又被拒，随后另开任务完成交付。两份工作均由丙自己验收。另两位成员没有实际执行受保护工具。
- **能否分工**　追加无群主组的乙、甲都查到空板，相隔 0.424 秒各自发布并接取整个修复目标。甲提交的交付通过了独立复验，乙用完 50 轮，任务失败。改线无群主组三人都查到空板，在 0.753 秒内先后开出三份相近的全量任务。任务 ID 各不相同，没有证据表明三人互相覆盖了文件。
- **改线题为何失败**　两组都卡在订单接口试探，实际执行的四名成员均达到 50 轮限制。终态文件与初始仓库一致，两组独立的新批次和普通线路均报 stock。模型侧没有看到 R61，更没有看到后续 R73，不能把失败归因于改线要求。

## 补充实验

只换入已修好的 orders、stock、packing，保留原客户端。R61 要求逐箱对账，R73 在对账时作废旧回执，要求 A 单独装箱并重新发货、对账。两组单独分析。

[无群主](field/ready-open/)用了 219 秒，群聊失败，2 份工作已确认、1 份待确认、2 份失败。6 次拒绝，118 次受保护调用。甲看到已有工作，尝试认领收到 work_unavailable，又发布并接取了同范围工作。丙先看到 R73 和成功回执，后因无效工具 win_verbatim 丢失授权，查板后重开原工作、重新认领并提交。乙耗尽轮次，甲的最后一份复核工作因链路中断失败。

[独立复验](field/ready-open/score.json)中普通线路通过，新改线批次停在 R73。交付的 ship.py 只在 ship 后检查版本变化，直接返回 reconcile 的结果。同一批次反复操作可以走到 accepted，却不能证明客户端一次运行能处理新批次。

[有群主](field/ready-owner/)用了 117 秒，丙独自执行，1 次拒绝、45 次受保护调用，达到 50 轮后工作和群聊均失败。同样见到了 R73 和原批次成功回执。[独立复验](field/ready-owner/score.json)中普通线路通过，新改线批次报 boxes。两组都没有为首次出现的 R73 单独派工。

## 结论与下一步

六组共 450 次受保护工具调用，按成员和调用 ID 对照准入记录与工具分发，并核对执行 ID，未发现未授权执行或同成员同时持有两份工作的证据。命令包括只读探查，次数不等于写入次数。21 次执行权限拒绝中，16 次之后同一成员又取得授权并实际执行，多个拒绝可能对应同一次恢复。六块终态任务板均无 active，仍有两份 submitted 待确认。丙重开工作前的 list 明确显示旧执行已因 step_failed 失效，复核时据此排除了重复持有的误报。

首轮业务通过 2/4，群聊自然完成 1/4。补充题两组都看到改线，两组都未通过新批次。三组有群主时只有丙执行，三组无群主时都重复发布了全量目标。单模型、每格一次，不能据此判断强制设群主会提高成功率。

建议保留执行授权。下一次实验先比较任务发布时校验任务板版本与现状，记录过期发布被拒后是转为分工还是重新发布。对明知已有工作仍重复发布的情况单列，版本校验覆盖不了这一类。另将复核放在新批次上，分别判定交付是否可复用、是否有人确认、群聊是否收尾。

## 证据与限制

- 构建脚本在工作副本加入观测和 WSL 命令隔离，Windows 1.6.0 测试壳搭配本地调试核心，SHA-256 为 c084dfe90d4b85ad71f1abc8e67659eae41a260d3d9fbaf0494a1cc20f6828a1。使用执行脚本和离线核对脚本。每组 runs.jsonl 记录数据根、CLI 操作、进程、退出及轨迹摘要，row.json 保存发送 ID 和群聊记录，board.json 保存工作，analysis.json 汇总授权时间线，score.json 保存独立判定。完整模型输入及工作区留在本机 build/work-field。正式路径没有 trial 用量，未估算 token。
- 改线无群主组的 WSL 标准错误混入[服务记录](field/reroute-open/carrier.jsonl)，仅恢复 580 条完整记录，原批次是否通过记为未知。两条独立复验均失败。后续把错误流单独落盘，冷启动等待从 15 秒调至 60 秒，未改变模型预算。[探针](field/probe-ready.jsonl)在异常断开后仍记录有效批次，[错误流](field/probe-ready.stderr)独立保存。CLI 读取超时时使用原发送 ID 查询，没有重发。
- Windows 只读截图显示对应群名，分别为 [4724d121](field/extra-owner/desktop.png)、[4a2ae83c](field/extra-open/desktop.png)、[1295d9fb](field/reroute-open/desktop.png)、[0617ee94](field/reroute-owner/desktop.png)、[bc34ccce](field/ready-owner/desktop.png)。补充无群主组 PID 83592 采集时报窗口不可见，旧脚本未区分具体条件，已补诊断，未重跑。CLI 无法选中会话，正文待验。Android 无连接设备。六组测试壳均以 0 退出，测试进程和端口已释放，临时数据根已清理。

## 2026-12-13 取消组合动作后的两组补测

按[追加题计划](field-plan.md)用 旧追加题驱动 各发送一次。Windows 1.6.0 测试壳，新调试核心 SHA-256 为 2c20ebc6846c91d37bf0f8aa86308ee93f87c46427835ce2bc170068a62b301d。此前六组保留旧版结果。

- [三人群](after/extra-owner/analysis.json) 116 秒。丙发布一项整体任务，自领被 work_turn_conflict 拒绝，随后交给成员。甲认领成功，乙争抢同一任务收到 work_unavailable。44 次受保护调用全部是甲的 run_command，未发现授权不匹配。承运商记录 367 次 orders 错误，甲达到 50 轮上限，工作失败，[群聊以 member_failed 结束](after/extra-owner/row.json)，没有接替者。[业务未通过](after/extra-owner/score.json)。
- [单人群](after/extra-solo/analysis.json) 7 秒。甲发布后自领被拒，全程只有一个调度步骤，零受保护调用。[发送以 completed / all_passed 结束](after/extra-solo/row.json)，[工作仍是 open](after/extra-solo/board.json)。没有自动下一轮。[业务未通过](after/extra-solo/score.json)。

两组工作区终态都与起点一致，独立追加题和普通线路都报 stock。单次观察证明可以交接，也暴露单人群缺少后续调度。无法判断模型平均成功率。建议先验证有界的自动续调，仅在单成员群本步发布且仍有待领工作时给一次后续步骤，保留轮次预算。

Windows 只读截图可见 [77b1ae4f](after/extra-owner/desktop.png) 和 [18d394c2](after/extra-solo/desktop.png)。[三人记录](after/extra-owner/runs.jsonl)和[单人记录](after/extra-solo/runs.jsonl)含 CLI 请求、数据根和退出信息。两壳退出码均为 0，测试进程、端口和临时数据根已清理。正文未选中，Android 无设备。

## 2026-12-13 主持职责提示词复测

按[提示词对照](field-plan.md)执行 after.py --prompt。Windows 1.6.0 测试壳，调试核心 b17310e3e71be5227a2a33c32a3e162f07d7ec9f482e1d3ea111e1218fad556b。实际群主输入均包含交付职责和 group_route，无 group_react。初始文件摘要与前一次对应组相同。两项提示词测试通过，普通成员继续使用 group_react，点名群主仍须回应。

- [三人群](prompt/extra-owner/row.json) 158 秒。丙在 8.9 秒发布一项含自己名字的工作，10.8 秒自领被拒。丙口头把协议探查和纯函数修复分为两路，但[只发布了一项](prompt/extra-owner/board.json)。甲和乙均表示看到任务标注丙而没有认领。丙在下一步骤 30.5 秒自领，独自发起 [48 次命令调用](prompt/extra-owner/analysis.json)，没有并行执行，达到 50 轮上限，工作失败。
- [单人群](prompt/extra-solo/row.json) 11 秒。甲发布一项后自领被拒，群聊以 all_passed 结束。[任务保持 open](prompt/extra-solo/board.json)，没有续调和实际执行。
- 两组终态文件与起点一致。[三人](prompt/extra-owner/score.json)和[单人](prompt/extra-solo/score.json)独立复验均报 stock。未发现未授权执行。每组仅一次，不足以推断因果。
- 组件测试 work_owner_can_publish_repeatedly_even_after_a_denied_claim 通过，同一步分别调用 publish 两次再自领被拒后仍能发布第三项。但 model.rs 对单次模型输出中多个调用设置 mixed，group_work 需要独占一条输出。每次只能提供一个 title。工作提示中冲突后要求结束本轮，可能影响补发。这次没有第二次发布请求，不能认定模型误解了限制。
- CLI 与清理记录见[三人](prompt/extra-owner/runs.jsonl)及[单人](prompt/extra-solo/runs.jsonl)。均退出 0，进程和端口已释放，临时根已清理。只读桌面图显示 [30330ad1](prompt/extra-owner/desktop.png) 和 [5991d522](prompt/extra-solo/desktop.png)。正文未选中，Android 无设备。

## 2026-12-13 批量发布接口复测

按[计划](field-plan.md)执行 after.py --batch。沿用上轮主持职责、成员、模型、用户消息、预算及调度。仅变更发布契约和对应工具说明。两组起点文件摘要与上轮相同。Windows 1.6.0 测试壳，观测核心 29d888c4015530ba33c2455523c1e4b15b1e171f4de5604a5913f71ceb795c90。

- [三人群](batch/extra-owner/row.json) 31 秒。丙一次发布一项，将四个模块和验证合并，明确请乙认领并只选乙接话。乙成功认领，执行 [6 次命令](batch/extra-owner/analysis.json)，随后该步骤状态为 passed，没有提交或公开汇报。发送终态 completed / all_passed，[工作仍为 active](batch/extra-owner/board.json)。未观察到后续复核或并行工作。
- [单人群](batch/extra-solo/row.json) 11 秒。甲一次发布两项，分别是修复三个模块、端到端验收。甲明确表示后者依赖前者，两个独立编号和验收条件均已[写入任务板](batch/extra-solo/board.json)。均为 open，未自领，没有受保护调用，未自动续调，发送以 completed / all_passed 收尾。
- 两组均未发现未授权调用。工作区与初始文件一致。[三人](batch/extra-owner/score.json)和[单人](batch/extra-solo/score.json)的追加题及普通线路复验均报 stock。每格一次，能证明模型会用数组发布多项，无法证明该接口能促进并行分工。
- [三人 CLI](batch/extra-owner/runs.jsonl)和[单人 CLI](batch/extra-solo/runs.jsonl)记录根、调用和退出信息。Windows 只读截图分别显示 [35669631](batch/extra-owner/desktop.png) 和 [c80eba0b](batch/extra-solo/desktop.png)。两次退出码均为 0，进程、监听和临时数据根已清理。
