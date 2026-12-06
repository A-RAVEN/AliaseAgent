# AliasAgent 工具与 Harness 体验报告

在 Windows 的 Codex 外部 Harness 单聊中，最影响使用的是中文路径搜索。中文文件可以正常创建、读取和编辑，但搜索结果中的路径可能无法直接交给读文件工具。建议先修复这条工作流，再完善命令结果和会话恢复。

## 工具实测

| 场景 | 观察结果 | 改进建议 |
| --- | --- | --- |
| 中文路径搜索 | `list_dir` 和 `read_file` 正常。通配搜索把 `中文.txt` 返回成 `ä¸­æ–‡.txt`，用这个路径读取会报文件不存在。向 `glob_file` 和 `grep_file` 传入精确的中文路径时，两者都报 `FormatException`。ASCII 文件名中的中文内容可以正常搜索。 | 同时覆盖精确路径和通配搜索。验收时直接把搜索结果传给 `read_file`，确认能打开同一个文件。 |
| 批量编辑 | 两条编辑中，一条唯一匹配，另一条匹配两次。工具拒绝整批，回读确认文件未改动。加上 `replace_all` 后，三处替换成功，并返回了行号。 | 保留整批校验。冲突时返回失败的编辑序号和匹配行号，减少一次重读。 |
| 命令结果 | `exit 7` 和短超时都返回 `isError: false`。退出码、超时标记和 stdout/stderr 放在文本里，自动化调用需要解析字符串。空输出也带了两条 spill 引用。 | 保持 `isError` 表达工具调用状态，另行透传 `exit_code`、`timed_out`、截断状态和 spill 引用。空输出省略引用。 |
| 长输出回读 | 中文长输出可以落盘并正确回读。读取偏移为 `3001` 时切中了 UTF-8 字符，工具报错。改到 `3000` 后读取成功。 | 提供可直接续读的 `next_offset`，或在切点错误里附上合法偏移。 |
| 工作目录 | AliasAgent 的 `run_command` 会明确拒绝工作区外的 `workdir`。当前会话里的 Codex 原生命令工具可以读取另一个目录。 | 在工具选择和调用记录里显示执行后端和实际工作目录，方便解释行为差异。 |

[搜索实现](../sidecar/src/tools.cpp) · [MCP 工具桥](../lib/services/external/mcp_server.dart) · [命令结果](../sidecar/src/command_tool.cpp) · [输出回读](../sidecar/src/spill.cpp)

## 会话与调度

### 会话恢复

当前 `thread/resume` 抛出异常时会尝试新开 thread，新 thread 只收到首轮情境和当前触发消息。用户在原聊天窗口说「接着做」时，模型可能拿不到前面确定的任务和约束。建议区分临时故障与确认丢失，重建时在聊天里标出恢复点，并补入该成员有权看到的近期上下文。

增加一个中断场景的验收：Codex 已收到消息，但 AliasAgent 还未提交投递水位，此时重试。检查重复投递是否会让模型把旧指令当成新任务。

[线程恢复](../lib/services/external/thread_lifecycle.dart) · [消息投递](../lib/services/external/external_delivery.dart)

### 群聊交卷

模型漏调 `group_react` 或 `group_route` 后，当前循环会持续开启新 turn，直到合法交卷或用户取消。建议展示已重试次数和耗时，并提供跳过当前成员的操作，保留「未交卷」状态供排查。

[交卷循环](../lib/services/external/reaction_loop.dart)

### 后台命令

后台命令已有提案。验收时可以用真实构建走完整条链路：Codex 通过 AliasAgent MCP 发起，聊天里能看到进度，结束后结果回到原会话，运行中也能取消。

[后台命令提案](../openspec/changes/add-background-command-jobs/proposal.md)

## 建议顺序

1. 修中文路径搜索，验证搜索结果能直接回读。
2. 透传结构化命令结果，给长输出提供可用的续读偏移。
3. 收窄 thread 重建条件，补上可见的恢复提示和投递重试测试。
4. 改善群聊重试的可见性，把 Codex 链路纳入后台命令验收。

文件、搜索、命令和 spill 来自本次 Windows 单聊实测。会话恢复、群聊及后台任务来自源码或提案审阅，未做故障注入和界面验收。
