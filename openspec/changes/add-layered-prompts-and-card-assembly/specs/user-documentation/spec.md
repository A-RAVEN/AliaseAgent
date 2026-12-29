## ADDED Requirements

### Requirement: 用户文档覆盖五层提示词加载、群级数据库片段组装与气泡卡片用法

用户指南与核心方法文档 SHALL 同步说明五层系统提示词加载顺序与优先级（L0 `{dataRoot}/AGENTS.md`、L1 仓根至工作区 `AGENTS.md`/`CLAUDE.md` 与 Codex / Antigravity（ACP）外部执行器去重及既有线程复用边界、L2 群共享片段、L3 模板/成员快照与群公告、L4 不可覆盖协议层）、按窗口比例截断说明、Web 卡片网格与气泡框组装操作（含 `Docs/user-guide/web-management.md`），以及纯 CLI `prompt.layers.inspect` / `dev-group open --group-fragment` / `workspace.show`（`promptLibrary`）用法与 `web-core-shim.md` 新方法登记。

#### Scenario: 文档可按代码核对新方法与分层规则

- **WHEN** 运行仓库文档与原生源检查脚本核对 `Docs/user-guide/`
- **THEN** `web-core-shim.md` 包含 `prompt.layers.inspect` 条目，且群聊、管理界面、CLI 与外部协作文档准确描述五层规则、群级片段组装与卡片气泡界面，无过时 `mcp-server` 引用。
