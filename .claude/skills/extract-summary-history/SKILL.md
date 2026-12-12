---
name: extract-summary-history
description: 把上下文压缩后「模型实际看到的上下文」抽成聊天窗口样式的文档（顺序严格 L2 → L1 → 原文）。当需要看压缩摘要长什么样、核对摘要质量、或把某次运行的投影留档时使用。
---

# extract summary history

把一次上下文压缩的结果（摘要节点 + 近端原文）导出成**只含上下文本身**的文档：像聊天窗口的历史那样，按 **L2 → L1 → 原文** 排列。

## 何时用

- 想看"压缩后的上下文到底长什么样"（尤其**摘要正文**）
- 核对摘要是否保住了关键信息（路径/决策/不变量）
- 把某次 live 运行或某个真实会话的投影**留档**

**与 UI 的分工**：应用里已有「真实上下文」页签（当前原生核心）可**实时**看；本 skill 用来产出**可留档、可对比**的文档。

## 格式（与产品一致，不许自创）

| 项 | 规则 | 依据 |
|---|---|---|
| 顺序 | **L2 → L1 → 原文** | 产品投影顺序 |
| 摘要排序 | `(covered_min_seq 升序, covered_max_seq 降序, level 降序)` —— L2 覆盖同段时排在其 L1 之前，从而**取代**它们 | 当前原生核心 投影组装处 |
| L1 前缀 | `## 更早上下文(压缩xN,非用户发言)` | `kSummaryMarker`，当前原生核心 |
| L2 前缀 | `## 更早上下文(压缩xN,层级2,非用户发言)` | `kLevel2SummaryMarker`，同上 |
| 原文范围 | **最后一条摘要 `covered_max_seq` 之后**的近端消息，按 `seq` 升序 | 投影语义 |
| 文档内容 | **只放上下文本身** —— 不要塞分析、表格、结论、"诚实边界" | 用户明确要求 |

## 步骤

使用已获授权的隔离库一致性快照，保留相关 WAL。在仓库根执行：

```powershell
python tools/extract_summary_history.py --db <快照路径> --session <会话ID> --out <输出文件>
```

脚本读取 messages 和 summary_nodes。用例结束前应保留读回证据，缺少原文时不得补写。只给 `--run-output` 时只能从日志提取已有摘要。活跃实现见 `rust/core-host/src/compaction_execution.rs` 与 `rust/core-host/src/native/store.rs`。
