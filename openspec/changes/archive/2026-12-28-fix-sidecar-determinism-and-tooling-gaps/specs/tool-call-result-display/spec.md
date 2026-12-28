## ADDED Requirements

### Requirement: 命令类工具卡清晰标注执行后端归属与工作目录

聊天界面渲染命令类工具调用（内置 `run_command`、应用桥 `mcp:aliasagent/run_command` 与外部原生 `command`）时，工具卡 SHALL 向用户清晰标注实际执行后端及工作区约束差异（区分受工作区范围约束的内置/应用桥命令与不受工作区限制的外部原生命令），并在调用参数包含执行目录时（兼容顶层 `cwd`、`workdir` 以及应用桥嵌套 `arguments.cwd`、`arguments.workdir`）直观展示实际执行目录，同时保持对既有历史消息记录的只读兼容。

#### Scenario: 三类命令工具卡展示各自后端标注与执行目录

- **WHEN** 聊天流分别渲染一次带 `workdir` 的内置 `run_command` 调用、一次带嵌套 `arguments.workdir` 的 `mcp:aliasagent/run_command` 调用以及一次带 `cwd` 的 Codex 原生 `command` 调用
- **THEN** 工具卡 SHALL 分别显示「内置命令 · 工作区范围」、「应用桥命令 · 工作区范围」与「Codex 原生命令 · 不受工作区限制」后端标识，并均展示对应的执行目录路径
