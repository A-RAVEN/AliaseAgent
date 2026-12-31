## ADDED Requirements

### Requirement: `find_symbol` 轻量代码符号定义与大纲定位
系统 SHALL 提供纯只读内置工具 `find_symbol`，用于在指定本地目录或单文件内定位主流编程语言的符号定义或提取单文件符号大纲，不修改任何文件、不依赖外部语言服务器进程：
1. **双模式入参**：
   - 传入非空 `query` 时按符号名检索定义，支持可选 `root`（搜索目录，相对工作区或绝对路径，省略且未传 `path` 时默认工作区）、`path`（限定单个文件或子目录，与 `root` 严格互斥）、`kind`（`fn` | `type` | `const` | `module`）、`exact`（默认 `false`，`true` 区分大小写精确匹配符号名，`false` 不区分大小写子串匹配）与 `max_results`（正整数，默认 `50`，上限 `200`）。
   - 省略 `query` 时进入单文件大纲模式，此时 SHALL 要求 `path` 指向存在的普通文件（且不得同时传 `root`），返回该文件全部可识别符号定义。
   - `query` 与 `path` 同时缺失、`path` 与 `root` 同时传入、或参数类型/范围非法（如未知 `kind`、`max_results <= 0` 或 `> 200`）时，SHALL 返回 `{"ok":false,"error":"..."}`。
2. **语言覆盖与扫描卫生**：
   - SHALL 覆盖 Rust（`.rs`）、C/C++（`.c/.cc/.cpp/.cxx/.h/.hh/.hpp/.hxx`）、C#（`.cs`）、TypeScript/JavaScript（`.ts/.tsx/.js/.jsx/.mjs/.cjs`）、Python（`.py`）、Go（`.go`）与 PowerShell（`.ps1/.psm1`）。
   - 扫描 SHALL 跳过单行与块级注释内容，目录遍历 SHALL 自动排除常见构建与依赖目录（如 `.git`、`target`、`node_modules`、`build`、`dist`、`bin`、`obj`、`__pycache__`、`.venv`），并跳过大于 `2 MiB` 或含 NUL 字节的二进制文件。
3. **确定性排序、缓存与截断提示**：
   - 匹配条目 SHALL 至少包含相对 `path`、`line`（1-based 行号）、`kind`、`name` 与单行 `signature`，并统一按 `path` 升序、`line` 升序确定性排列。
   - 当命中条数超过 `max_results` 时，返回 SHALL 仅保留前 `max_results` 条，设置 `"truncated": true`，并在返回文本中写明本次返回条数及至少一条可照抄的收窄/扩大查询方式（不得编造未扫描完的总数）。
   - 同一文件未变更时（路径、修改时间与字节数一致），进程内 SHALL 可复用缓存的符号解析结果；文件修改后再次查询 SHALL 返回最新定义。

#### Scenario: 按符号名跨目录查找定义并按路径与行号确定性排序
- **WHEN** 在包含多个源码文件的工作区调用 `find_symbol`，传入 `{"query": "resolve_output", "kind": "fn"}`
- **THEN** 工具返回 `{"ok": true}` 及匹配的 Rust 函数定义条目（含相对 `path`、1-based `line`、`kind: "fn"`、`name` 与 `signature`），且排除注释中的同名文本与 `target/`、`node_modules/` 下的构建产物，多次调用返回顺序完全一致

#### Scenario: 仅传 `path` 获取单文件符号大纲
- **WHEN** 调用 `find_symbol` 仅传入 `{"path": "rust/core-host/src/native/tools.rs"}`（不传 `query`）
- **THEN** 工具返回该文件的符号大纲列表（按行号升序），列出顶层结构体、枚举、函数与模块声明，帮助调用方直接按行号精确 `read_file`

#### Scenario: 超过 `max_results` 截断并给出条数与可照抄提示
- **WHEN** `find_symbol` 匹配条目超过请求的 `max_results`
- **THEN** 返回仅包含 `max_results` 条结果且 `"truncated": true`，并在文本中明确说明已返回条数及增大 `max_results` 或限定 `path`/`kind` 的可照抄写法

#### Scenario: 非法入参或缺失文件返回明确错误
- **WHEN** 调用 `find_symbol` 时同时省略 `query` 与 `path`、传入不支持的 `kind`、或单文件大纲模式传入目录/不存在路径
- **THEN** 工具返回 `{"ok": false, "error": "..."}` 明确指出原因，不崩溃且不写磁盘

### Requirement: `find_symbol` 工具注册、只读并行与开发预设接入
`find_symbol` SHALL 独立于搜索后端配置始终注册在内置工具目录中，并按与 `grep_file` 一致的只读工具权限边界接入系统：
- 列入 `template.list` 的 `file-read` 工具组、模板默认工具列表及三个开发角色预设（`dev-owner`、`dev-coder`、`dev-reviewer`）；
- 列入只读并行工具批次，可与 `read_file`、`grep_file`、`glob_file`、`list_dir` 并行执行；
- 在群工作流中归类为只读辅助定位工具（工作证据展示为 `符号定位`），仍严格受模板 `tools` 与成员 `overrides.toolsSubset` 约束（未开放给该成员时不出现）。

#### Scenario: 开发角色预设与只读并行批次包含 `find_symbol`
- **WHEN** 查询 `template.list` 或在包含 `find_symbol` 的单聊/开发群轮次中同时发起多个只读定位工具调用
- **THEN** `template.list` 的 `file-read` 工具组与 `dev-owner`/`dev-coder`/`dev-reviewer` 预设均包含 `find_symbol`；同轮多个 `find_symbol`/`read_file` 调用按只读并行批次执行且工作证据记为 `符号定位`

#### Scenario: 模板或成员子集未开放 `find_symbol` 时严格隐藏
- **WHEN** 某成员的生效工具集合排除了 `find_symbol`
- **THEN** 该成员的模型请求工具清单中 SHALL NOT 出现 `find_symbol`，也不影响其他开放该工具的成员
