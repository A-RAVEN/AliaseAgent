## Why

在大仓库（如 `CascadedEngine`）实战使用 AliasAgent 开发群时，有两个高频拖慢效率的痛点：
1. **找定义与看文件结构全靠多次 `grep_file` + `read_file`**：群主和编码员一轮常连续调用 5–10 次文本搜索来找类、函数、结构体或接口定义，既拉长耗时又浪费上下文。
2. **群链失败或中断后需要人工拼续跑提示**：成员步失败、超时或中断后，外部 Agent 必须先查 `dev-group status`，再手工抄写未结单工单编号、状态和上次失败原因拼成长文发给群主，重复且容易漏单或误撞运行中/重启阻塞态。

## What Changes

- **新增轻量只读代码符号定位工具 `find_symbol`（纯 Rust 实现，零 C++ ABI 改动、零新增 Cargo 依赖）**：
  - 支持两种常用模式：① 按符号名查定义（`query`，可选 `root`、`path`、`kind`、`exact`、`max_results`）；② 单文件符号大纲（仅传 `path` 不传 `query`，列出文件内顶层/成员符号与行号）。
  - 覆盖主流开发语言（Rust、C/C++、C#、TypeScript/JavaScript、Python、Go、PowerShell），内置常见构建/依赖目录排除、二进制/大文件跳过与按 `(path, mtime, len)` 的进程内轻量缓存，匹配结果按路径与行号升序确定性返回，截断时给出返回条数与可照抄取回提示。
  - 接入只读并行工具批次、工作证据归类（`符号定位`）、模板默认工具列表、`file-read` 工具组及开发角色预设（`dev-owner` / `dev-coder` / `dev-reviewer`）；**不新增任何独立用户界面按钮或面板**（遵守第一原则：只供 Agent 使用的工具留在工具库中）。
- **新增纯 CLI 一键续跑命令 `aliasagent dev-group resume`**：
  - 复用既有只读接口（`group.chain`、`group.work.list`、`group.work.get`）与外部参与者委托通道（`participant delegate` + 既有等待循环），自动汇总未结单工作（排除 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 等终态）与上次链错误生成结构化续跑指令交回群主，支持 `--note` 补充说明、`--dry-run` 只读预览、`--request-id`（别名 `--client-request-id`）/ `--previous-request-id` / `--caller-id` / `--timeout-ms` / `--auto-start-background`。
  - 程序化守门：群链仍在运行中或存在在途 `backgroundJobs` 时拒绝叠发续跑；全量 `works[]` 存在 `restartBlocked` / `hasUnknownOperation` 或 `pendingDirectOperations` 非空时阻止绕过核销直接续跑并附带 `resolveHint`；群内无未结单工作且无链错误（且未传 `--note`）时返回 `resumed: false, reason: "nothing_to_resume"` 不惊动群主。
  - 同步更新 CLI 帮助（`usage.txt`）、外部 Agent 提示词（`external_guide.rs`）与用户文档。

## Capabilities

### New Capabilities
- *(无新增独立顶层规格目录；分别并入既有 `file-search` 与 `agent-management-cli` 规格)*

### Modified Capabilities
- `file-search`: 新增只读代码符号定义查找与单文件大纲工具 `find_symbol`（参数契约、语言范围、目录排除、结果排序、截断提示、模板与开发角色预设注册及只读并行执行）。
- `agent-management-cli`: 扩展 `dev-group` 纯 CLI 子命令集，新增 `dev-group resume`（运行中/重启阻塞安全守门、无待续项幂等返回、`--dry-run` 预览、结构化续跑委托与既有等待/退出码契约，以及 `external_guide` 提示词同步）。

## Impact

- **Rust 核心与工具层**：新增 `rust/core-host/src/native/tools/symbols.rs`；修改 `rust/core-host/src/native/tools.rs`、`rust/core-host/src/native/tool_definitions.json`、`rust/core-host/src/native/chat/model.rs`、`rust/core-host/src/native/chat/work.rs`、`rust/core-host/src/native/chat/work/automatic.rs`、`rust/core-host/src/native/chat/work/proof.rs`、`rust/core-host/src/native/store/templates.rs`、`rust/core-host/src/native/store/template_fields.json`（不改动 `video_tools.rs` 冻结历史快照 `base`）。
- **Rust CLI 与提示词层**：修改 `rust/core-host/src/bin/aliasagent/dev_group.rs`、`rust/core-host/src/bin/aliasagent/usage.txt`、`rust/core-host/src/bin/aliasagent/tests.rs`、`rust/core-host/src/external_guide.rs`。
- **用户可观察结果与真实依赖**：
  - 用户无需操作任何新按钮；在开发群对话或外部 Agent 协作中，Agent 可一次用 `find_symbol` 精准定位符号/文件大纲（默认聊天仍只见进展和结果，过程详情可见 `符号定位` 摘要），外部 Agent 遇群链中断只需跑一条 `aliasagent dev-group resume --group <G>` 即可安全预览或续跑。
  - 真实路径验收依赖唯一本机开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%/.aliasagent-dev`）及已配置的本机网关模型（无需真机手机、无需重新登录）；纯 CLI 单元测试与工具单元测试在离线环境即可完整执行。
- **不涉及**：C++ Sidecar ABI 不变、桌面壳/Web UI 不新增控件、不引入 `mcp-server`、不新增外部语言服务器/LSP 进程或 Cargo 依赖。
