# gateway-context-usage

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-ea19b76f27f0ce3f.cf77688c286815d4 两个成员交错调用并穿插后台摘要

**每次普通网关尝试独立对账** · 主规格

- **WHEN** 甲首次请求后调用工具并继续，乙同时发言，后台另有摘要完成
- **THEN** 各次请求分别对应自己的出站投影与终态，工具续轮不累加前一次输入，摘要和乙的回报不能更新甲的主快照

### S-5ef493cb010f5b7b.6f5d0a69445482cb 预检拒发、超限重试及取消

**每次普通网关尝试独立对账** · 主规格

- **WHEN** 本地拒发一个候选，另一次实际出站后超限并合法重试，用户取消后旧终态迟到
- **THEN** 拒发记录无实际出站和实测值，重试关联原尝试并保留原始错误阶段。重复或迟到终态不重复计量、不改变取消结果、不替换较新的证据

### S-f6aea964e84df6df.c92570cd97c17fe3 重启恢复

**每次普通网关尝试独立对账** · 主规格

- **WHEN** 在网关出站后、收到完整用量前核心中断，或打开没有本功能记录的旧库
- **THEN** 已记录的尝试保留最后可证阶段，缺少终态明确显示中断或未知。旧记录不虚构用量，不为取数补发请求

### S-2ebfbfa1b55633b7.a91a1af1791e0039 互斥字段与已含缓存的总数

**按已确认的协议语义核算完整输入** · 主规格

- **WHEN** 一种协议报告互斥输入 5、读取 7、创建 11，另一种协议报告总输入 23 且命中 7
- **THEN** 两者的 A 都为 23。写入分档、别名、输出和已含的缓存明细均不重复相加

### S-d748f837db1b8c95.599a3568762f2073 流首尾、缺数及未知语义

**按已确认的协议语义核算完整输入** · 主规格

- **WHEN** 首帧有输入，末帧补充输出或重复累计值，或者只收到无法确认是否含缓存的 35
- **THEN** 按协议合并同一请求各字段，累计值不累加。缺失、冲突、负数、溢出或无法解释的用量保留原因，A 未知时不得填零或进入校准

### S-fc56c08226600784.7b14fb16627fd21b 只有单个有效读数或同一批数据被用来选规则

**校准依据可复核** · 主规格

- **WHEN** 还没有独立验证样本，或无法核对每次调用
- **THEN** 保留原估算并报告缺口，不把旧比值、训练样本或跨模型平均值作为启用依据

### S-f0d1b108d0359e4b.0c001b8a13f130e6 改名后重建依据

**计量准入不依赖用户自定别名** · correct-context-calibration-and-threshold-fallback (ADDED)

- **WHEN** 相同已验证服务只改本地别名，随后重新形成符合要求的有效连续请求
- **THEN** 计数确认和校准资格与更名前同条件一致，不跨账号、执行或不连续前缀借用旧数值

### S-0c6ebae906b5a00f.19ff32bd55d87778 同名换上游或用量不可解释

**计量准入不依赖用户自定别名** · correct-context-calibration-and-threshold-fallback (ADDED)

- **WHEN** 显示名和本地地址不变但上游或计数语义变化、字段冲突、确认不足或不满足复用条件
- **THEN** 失效对应依据，保留原始计数和真实回退原因。无法确认的实际输入保持未知，不用本地估算冒充回报，不为取样重复发送

### S-62fa5c0c848313c8.58b20cea45105a5c 连续大上下文未命中触发诊断告警与可恢复保护

**持久记录前缀指纹、缓存命中拆分与雪崩诊断保护** · fix-group-kv-cache-and-compaction-reliability (ADDED)

- **WHEN** 一名成员在支持缓存计数的端点上单次运行中连续 3 次大上下文工具续轮的实测缓存命中率低于 20%
- **THEN** 核心记录结构化 `cacheAnomaly` 诊断并可通过 `group.task.get` 与 `context.usage.list` 读取
- **AND** 若累计未命中输入继续越过由模型窗口派生的安全保护阈值且整体命中率仍低于 30%，核心以 `cache_miss_storm_stopped` 可控中止本轮并保留完整历史与已完成工作，绝不关闭后续上下文压缩

### S-dbaea1ba54293312.d3314f87a8a7abdf 非缓存本地模型不误触雪崩告警或中止

**持久记录前缀指纹、缓存命中拆分与雪崩诊断保护** · fix-group-kv-cache-and-compaction-reliability (ADDED)

- **WHEN** 本地模型端点在多步大上下文工具调用中未返回任何缓存读/写计数字段
- **THEN** 记录保持 `cacheHitRatio = null`，既不触发 `cacheAnomaly` 也不中止正常运行

### S-4738998e66fe42ec.2c1b3d45d0b75517 Anthropic 风格高缓存命中回报自证互斥并恢复校准

**无歧义 `/v1/messages` 互斥分拆的真实输入确认** · fix-group-kv-cache-and-compaction-reliability (ADDED)

- **WHEN** `/v1/messages` 成功请求返回 `input_tokens=184`、`cache_read_input_tokens=222208`、`cache_creation_input_tokens=0` 且无 `prompt_tokens`
- **THEN** 系统按 `messages.exclusive_proven.v1` 确认 `actualInputTokens=222392`，不再标为 `unverified_split`，并允许后续同前缀请求利用该样本校准本地估算

### S-87b375747b786bd9.ffa92d9b277a74d4 首次零缓存且无独立总量的未知转发代理仍保守拒认

**无歧义 `/v1/messages` 互斥分拆的真实输入确认** · fix-group-kv-cache-and-compaction-reliability (ADDED)

- **WHEN** 一个尚未自证互斥的 `/v1/messages` 端点首次返回 `input_tokens=5000`、`cache_read_input_tokens=0`、`cache_creation_input_tokens=0` 且无 `prompt_tokens`
- **THEN** 系统保持 `actualInputTokens=null` 与 `reason="unverified_split"`，不猜测其语义
