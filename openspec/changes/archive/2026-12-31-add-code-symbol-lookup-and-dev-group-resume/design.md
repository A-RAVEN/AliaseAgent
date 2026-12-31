## Context

在大仓库实战中，AliasAgent 开发群的两类高频摩擦都已有明确实证：
1. **代码导航层**：现有内置文件搜索仅包含 `glob_file` 与 `grep_file`（均经 C++ Sidecar 调 `rg`）。模型查找函数、类型、结构体、接口定义或浏览大文件结构时，只能反复 `grep_file` 再 `read_file`。另一方面，`rust/core-host/src/native/tools.rs` 已原生承载不依赖 C++ FFI 的只读工具（如 `get_current_time`），且 `model.rs`、`work.rs`、`work/automatic.rs`、`work/proof.rs`、`templates.rs` 已有清晰的只读工具接入点。
2. **外部 Agent 协作层**：`rust/core-host/src/bin/aliasagent/dev_group.rs` 已封装 `open`、`list`、`delegate-wait`、`wait`、`status`、`summary` 六个纯 CLI 组合命令，其中 `collect_status_with` 能精确识别活跃工单、运行中成员步与重启阻塞（`restartBlocked` / `hasUnknownOperation`），`wait_for_delegation_with` 统一处理委托等待与退出码。目前缺少一条把“查未结单状态 → 安全守门 → 拼装续跑指令 → 委托并等待”串起来的 `dev-group resume`。

## Goals / Non-Goals

**Goals:**
- 新增纯 Rust 轻量只读工具 `find_symbol`，零新增 Cargo 依赖、零 C++ Sidecar ABI 改动，一次调用完成跨目录符号定义查找或单文件符号大纲提取。
- 让 `find_symbol` 融入既有只读并行执行、工作证据归类（`符号定位`）、模板默认工具集、`file-read` 工具组和开发角色预设（`dev-owner` / `dev-coder` / `dev-reviewer`）。
- 新增纯 CLI 命令 `aliasagent dev-group resume`，复用既有只读 RPC 与外部参与者委托通道，实现失败/中断后的一键安全续跑与 `--dry-run` 预览，并同步更新 `usage.txt` 与 `external_guide.rs`。

**Non-Goals:**
- 不引入外部 LSP 进程、tree-sitter C/C++ 编译依赖或跨仓库语义引用图（保持零外设、冷启动快、全平台纯 Rust 标准库可编译）。
- 不修改 C++ Sidecar 导出函数与 `sidecar.dll` 二进制接口。
- 不在桌面端或移动端新增工具按钮、续跑弹窗或 `mcp-server`。
- `dev-group resume` 绝不自动调用 `group.work.resolve` 核销重启阻塞工单，也不在群链运行中强行叠发新委托。

## Decisions

### D1. `find_symbol` 采用纯 Rust 模块（`rust/core-host/src/native/tools/symbols.rs`）
- **方案**：在 `tools.rs::execute_scoped` 中直接把 `"find_symbol"` 经 `tokio::task::spawn_blocking` 分派给 `symbols::run(workspace, input)`，不经过 C++ Sidecar FFI。
- **理由**：避免跨语言 ABI 扩展与 MSVC/CMake 重编；Rust 原生 UTF-8 与 `Path`/`fs` 处理在 Windows 路径与中文目录下更安全；单测可直接在 `cargo test` 中毫秒级覆盖全部语言与边界条件。
- **备选方案**：在 C++ `sidecar/src/tools.cpp` 中增加导出或引入 `tree-sitter` crate。前者增加双语言维护成本，后者显著拉长构建时间且超出轻量符号定位需求。

### D2. 单工具双模式 + 词法行扫描 + 轻量文件缓存
- **入参契约**：
  - `query`（可选 string）：符号名匹配关键字；省略时进入**单文件大纲模式**，此时 `path` 必填且必须指向普通文件。
  - `path`（可选 string）：单文件或子目录路径（相对工作区或绝对路径）；与 `root` **严格互斥**，同时传入非空 `path` 与 `root` 时直接返回 `{"ok":false,"error":"..."}`。
  - `root`（可选 string）：搜索根目录（相对工作区或绝对路径，省略且未传 `path` 时默认为当前工作区）。
  - `kind`（可选 enum：`fn` | `type` | `const` | `module`）：按符号大类过滤。
  - `exact`（可选 bool，默认 `false`）：`true` 时按完整符号名精确匹配（区分大小写），`false` 时按不区分大小写的子串匹配；结果顺序统一按 `(path 升序, line 升序)` 确定性排列。
  - `max_results`（可选正整数，默认 `50`，上限 `200`）。
- **扫描策略**：
  - 支持主流后缀：Rust (`.rs`)、C/C++ (`.c/.cc/.cpp/.cxx/.h/.hh/.hpp/.hxx`)、C# (`.cs`)、TS/JS (`.ts/.tsx/.js/.jsx/.mjs/.cjs`)、Python (`.py`)、Go (`.go`)、PowerShell (`.ps1/.psm1`)。
  - 逐文件线性扫描，跟踪块注释（`/* ... */`）与常规单行注释（`//`、`#`），剥离前导可见性/修饰符（`pub(...)`、`async`、`unsafe`、`extern`、`export`、`default`、`static`、`virtual`、`override`、`readonly`、`const` 等）后识别声明头，提取 `{line, kind, name, signature}`（`signature` 裁剪首尾空白并截断至 160 字符）。
  - 遍历目录时跳过常见构建与依赖目录（`.git`、`target`、`node_modules`、`build`、`dist`、`bin`、`obj`、`.vs`、`.vscode`、`.idea`、`__pycache__`、`.venv`、`vendor`、`.next`），跳过大于 `2 MiB` 或前 4 KiB 含 NUL 字节的二进制文件；对单文件扫描结果按 `(canonical_path, mtime_nanos, len)` 缓存（上限 4,096 项，满时淘汰旧项）。
  - 确定性排序：结果统一按相对路径升序、同文件按行号升序；超过 `max_results` 时返回 `"truncated": true`、已返回条数，以及一条可照抄的收窄/扩大提示（如增大 `max_results` 或限定 `path`/`kind`）。

### D3. 全链路工具注册与权限对齐 `grep_file`
- `tool_definitions.json` 新增 `find_symbol` 定义；`template_fields.json` 的 `file-read` 工具组补充 `find_symbol`；
- `templates.rs` 的 `DEFAULTS` 以及 `role_presets()` 中 `dev-owner`、`dev-coder`、`dev-reviewer` 均加入 `find_symbol`；
- `model.rs` 只读并行白名单、`work.rs`、`work/automatic.rs`（含 `remember_read` 只读恢复白名单）、`work/proof.rs`（`label => "符号定位"`、`auxiliary => true`、`resource_fields => &["path", "root"]`、`identity()` 缺省 `path`/`root` 补 `"."`、`sources()` 提取 `path`/`root`）全部对齐 `grep_file`；
- 既有模板的显式 `toolsSubset` 与 `video_tools.rs` 冻结 16 项历史 `base` 快照保持不变（不改 `video_tools.rs`，不越权放宽）。

### D4. `dev-group resume` 纯 CLI 组合与安全守门
- **命令形态**：
  ```text
  aliasagent [环境选项] dev-group resume --group <G> [--caller-id <ID>] [--request-id <K>] [--previous-request-id <P>] [--note <说明>] [--timeout-ms <毫秒>] [--dry-run] [--auto-start-background]
  ```
- **执行流程（零新增 RPC）**：
  1. 校验参数（`--group` 必填；`--request-id` 兼容别名 `--client-request-id`；非 `--dry-run` 时须提供 `--caller-id` 或 `ALIASAGENT_CALLER`；`--timeout-ms` 与 `delegate-wait` 一致默认 `60000`；非法参数联网前退出 `2`）。
  2. 调用现有 `collect_status_with(group, previous_request_id, None, caller_id, ...)` 读取 `chain`、`runningSteps`、`backgroundJobs`、`works`（含 `restartBlocked`、`hasUnknownOperation`、`resolveHint`）与 `pendingDirectOperations`。
  3. **守门 1（运行中保护）**：若 `chain.status == "running"`，或 `runningSteps` / `chain.runningMemberIds` / `backgroundJobs` 任一非空，通过 `Error::Method(json!({...}))` 向 **stderr** 输出结构化诊断并返回退出码 `4`（引导改用 `dev-group wait`、`dev-group status` 或按需 `group.job.kill`），绝不叠发委托。
  4. **守门 2（重启阻塞保护，在未结单过滤之前检查全量状态）**：若全量 `works[]` 中任一工单 `restartBlocked == true` 或 `hasUnknownOperation == true`，或顶层 `pendingDirectOperations` 非空，通过 `Error::Method(json!({...}))` 向 **stderr** 输出阻塞工单/`pendingDirectOperations` 及 `resolveHint` 并返回退出码 `4`，绝不自动核销或强行续跑。
  5. **未结单筛选与守门 3（无事可续幂等返回）**：严格对齐核心 `work.rs` 终态集合，排除 `state` 为 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 的工单，将其余未结单工作（如 `open` / `active` / `proposed` / `stopping` 及兼容旧态 `submitted`）归入 `pendingWorks`。若 `pendingWorks` 为空、且 `chain.error` 为空、且未传 `--note`，向 **stdout** 输出 `{"groupId": G, "resumed": false, "reason": "nothing_to_resume", "chainStatus": ..., "pendingWorks": []}` 并返回退出码 `0`。
  6. **续跑指令拼装（纯函数 `build_resume_prompt`，便于单测）**：确定性汇总上次链状态/错误（如有）、全部未结单工单的 `id` / `title` / `state` / `runner`、可选 `--note`，并明确提示群主复用既有未结单工单安排续做、避免重复建单。
  7. **`--dry-run` 分支**：直接返回退出码 `0` 与 `{groupId, resumed: false, dryRun: true, prompt, pendingWorks, chainStatus, chainError}`，不发任何委托。
  8. **正式委托分支**：复用 `participant::invoke_action_quiet(endpoint, caller_id, "delegate", ...)`（带 `clientRequestId` 与可选 `previousRequestId`）+ `wait_for_delegation_with` 等待终态，沿用既有退出码 `0`/`5`/`6` 与单行等待提示，并在返回 JSON 中附带 `resumed: true`、`resumePrompt`、`pendingWorkCount`。

## 交互与验收边界

- **普通用户看到什么**：界面零新增按钮或表单。群聊默认视图继续只展示实质进展和最终结果；展开「查看过程」可看到成员调用 `符号定位` 的只读摘要，以及外部 Agent 经 `dev-group resume` 发出的续跑委托消息。
- **Agent 怎样协作**：群主/编码员/审查员在阅读大仓库时可直接并行调用 `find_symbol` 查定义或文件大纲；外部编程 Agent 在委托失败或中断后，通过 `aliasagent dev-group resume --group <G> [--dry-run]` 安全检查并一键续跑。
- **开发者在哪里查证**：原群「真实上下文」与 `history_events` 完整记录 `find_symbol` 工具入参/返回与 `dev-group resume` 委托原件；CLI 输出结构化 JSON 供脚本核验。
- **验证分层**：
  - **离线工程回归**：`cargo test` 覆盖 `symbols.rs`（7 种语言、单文件大纲、精确/模糊匹配、注释跳过、目录排除、二进制跳过、截断提示、缓存命中与 mtime 失效、只读并行接入）与 `dev_group.rs`（参数解析、运行中拒绝、重启阻塞拒绝、无待续幂等、`--dry-run`、续跑正文拼装、退出码 `0`/`2`/`4`/`5`/`6`、`external_guide` 同步）。
  - **唯一开发版真实路径验收**：在 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`（`%USERPROFILE%/.aliasagent-dev`）启动开发版，验证：① 真实模型在开发群内调用 `find_symbol`（查询 + 大纲）返回真实源码定义并在同窗截图可见；② 真实执行 `aliasagent --profile dev dev-group resume --dry-run` 及真实续跑委托，用 `group.view` / `context.history` / `dev-group summary` 核对原群真实上下文与实窗截图。

## Risks / Trade-offs

- **轻量词法扫描 vs 完整语法树**：C++ 复杂宏/多行模板签名或极端非标准排版可能漏检少数符号 → 定位为“快速初定位 + 配合 `grep_file`/`read_file`”，并在工具描述中写明其轻量定位定位，确保零误崩溃、零阻塞与毫秒级速度。
- **现有旧模板的 `tools` 列表**：用户早已自定义保存的旧模板若显式固定了 `tools` 列表，不会强行改写其配置；新模板、默认工具集及 `dev-owner`/`dev-coder`/`dev-reviewer` 预设自动包含 `find_symbol`，旧模板可在模板设置中按需勾选。
- **`dev-group resume` 依赖 `ALIASAGENT_CALLER` 或 `--caller-id`**：未授权外部调用者执行正式续跑会被参与通道拒绝；`--dry-run` 仅依赖本机只读 RPC，无需发送权限，便于先核对再执行。
