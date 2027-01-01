# file-search Specification

## Purpose
本文件规定按文件名/内容搜索工作区的两个工具（`glob_file`、`grep_file`）的行为：模式语义、结果截断与取回入口、沙箱范围与错误处理。
## Requirements
### Requirement: glob_file pattern-based file lookup
The system SHALL provide a `glob_file` tool that finds files under the selected local search root matching a glob pattern, with recursive traversal. The pattern SHALL support `*` (within a segment), `**` (across directories), `?` (single character), and `!` negation (gitignore-style globs — `Docs/ripgrepDoc.md` section 2 documents the gitignore-style semantics and `!` negation; the exact `*`/`?`/`**` matching rules are documented only by inference from "match .gitignore globs" and are UNVERIFIED, to be confirmed by live testing during implementation). The response SHALL list matching file paths relative to the search root (the workspace root by default), truncated to a configurable `max_results` (default 200); when truncated, the response SHALL include `"truncated":true`. The implementation SHALL be backed by ripgrep subprocess (`rg --files --no-require-git -g <pattern> <root>`, with `--no-require-git` ensuring gitignore rules are honored outside a git repository — `Docs/ripgrepDoc.md` section 8); if ripgrep is unavailable, the tool SHALL return a clear error stating how to install/place it. Exit codes SHALL be mapped per `Docs/ripgrepDoc.md` section 4: exit 0 (files found) and exit 1 (no files matched — a normal empty result, SHALL return an empty list, NOT an error) are successful; exit 2 (error) SHALL return `{"ok":false}` with a stderr-based message. Glob patterns SHALL be validated against an allowed character set before being passed to the subprocess; patterns containing a `..` path segment (a directory-traversal segment) or absolute paths SHALL be rejected (a `..` that is part of a single filename, e.g. `a..b.txt`, SHALL NOT be rejected). The subprocess SHALL be terminated after a 30s timeout. When the response is truncated, it SHALL additionally state how many entries it did return and give one copyable way to get the rest (a larger `max_results` value, written so the caller can copy it) — `"truncated":true` alone SHALL NOT be the only signal.

#### Scenario: Find files by extension
- **WHEN** `glob_file` is called with `{"pattern": "rust/**/*.rs"}`
- **THEN** all matching `.rs` files under `rust/` are returned as relative paths, including nested directories
- **NOTE** the `**` (across directories) semantics are UNVERIFIED in `Docs/ripgrepDoc.md` (inferred from gitignore-style globs, same as `?`); live confirmation is required during implementation, and any discrepancy SHALL be reported to the user before adjusting this acceptance criterion

#### Scenario: Pattern without slash does not traverse segments
- **WHEN** `glob_file` is called with `{"pattern": "foo"}` and a file `foo/bar` exists
- **THEN** `foo/bar` is NOT returned (per ripgrep man page: "`foo/bar` does not match the glob `foo`"); matching subdirectories requires an explicit `foo/**` pattern

#### Scenario: Question mark matches single character
- **WHEN** `glob_file` is called with `{"pattern": "test/??_*"}`
- **THEN** only files whose name starts with two arbitrary characters followed by `_` match
- **NOTE** this scenario's semantics are UNVERIFIED in `Docs/ripgrepDoc.md` (inferred from gitignore-style globs); live confirmation is required during implementation. If actual rg behavior differs from this scenario, the implementation SHALL record the discrepancy and report it to the user — adjusting this acceptance criterion requires explicit user approval (per project rules)

#### Scenario: Glob negation
- **WHEN** `glob_file` is called with a single pattern string beginning with `!` (e.g. `{"pattern": "!**/*.log"}`)
- **THEN** files matching the negated glob are excluded (single-pattern form only; the tool signature takes one pattern string, so multi-glob "later globs override earlier ones" precedence is NOT expressible through this tool — `Docs/ripgrepDoc.md` section 2)

#### Scenario: Default and explicit search root
- **WHEN** `glob_file` is called
- **THEN** the optional `root` SHALL select a local directory inside or outside the workspace. Relative roots resolve against the workspace, and omission keeps the workspace default

#### Scenario: Result truncation
- **WHEN** more matches exist than `max_results`
- **THEN** the response SHALL contain at most `max_results` entries and include `"truncated":true`
- **NOTE** the implementation SHALL determine truncation by attempting to read one additional entry beyond `max_results` (if the total count is exactly `max_results`, no truncation is reported — avoiding a false `truncated:true` when the process is stopped at the limit)

#### Scenario: Path traversal rejected
- **WHEN** the pattern contains a `..` path segment or is an absolute path
- **THEN** the request SHALL be rejected before subprocess invocation
- **AND** a pattern whose `..` is inside a single filename segment (e.g. `a..b.txt`) SHALL NOT be rejected

#### Scenario: No files matched is success
- **WHEN** `glob_file` matches nothing (rg exit code 1)
- **THEN** the response SHALL be `{"ok":true}` with an empty list — NOT an error (exit 1 is a normal no-match result per `Docs/ripgrepDoc.md` section 4)

#### Scenario: Subprocess timeout
- **WHEN** the rg subprocess does not complete within 30s
- **THEN** the subprocess SHALL be terminated and the response SHALL be `{"ok":false}` with a timeout error

#### Scenario: rg missing
- **WHEN** ripgrep binary is not found
- **THEN** the response SHALL be `{"ok":false, "error":"..."}` explaining that ripgrep is required and how to install it

#### Scenario: 截断时给出条数与取回入口
- **WHEN** `glob_file` 的结果被 `max_results` 截断
- **THEN** 返回文本 SHALL 同时含本次返回了多少条、以及一个可照抄的取回写法（把 `max_results` 调大）；只回 `"truncated":true` SHALL 算不满足本场景

### Requirement: grep_file regex content search
The system SHALL provide a `grep_file` tool that searches file contents under the selected local search root using a regular expression, returning matches as `path:line:text` entries with line numbers, with paths returned relative to the selected search root. The line-number base is UNVERIFIED — `Docs/ripgrepDoc.md` does not document the `--json` schema; implementation SHALL confirm the actual field structure live and, if actual behavior differs from this requirement's scenarios, SHALL record the discrepancy and report it to the user — adjusting this acceptance criterion requires explicit user approval (per project rules). It SHALL support optional `glob` filtering (search only files matching a glob; the glob SHALL pass the same character-set validation as `glob_file`), `ignore_case` (default false, maps to rg `-i`), and `max_results` (default 100; when truncated the response SHALL include `"truncated":true`). Gitignore handling SHALL follow ripgrep's documented semantics: gitignore rules are honored with `--no-require-git` so they apply even outside a git repository, and `.ignore`/`.rgignore` are always honored (`Docs/ripgrepDoc.md` section 8); note that a non-empty `glob` overrides ignore logic per rg's documented `-g` semantics ("always overrides any other ignore logic"), so files matching the glob are searched even if gitignored. Whether rg skips binary files is UNVERIFIED in `Docs/ripgrepDoc.md` — the implementation SHALL rely on rg's actual behavior and record the result in the doc; this spec SHALL NOT promise binary skipping as a requirement. The implementation SHALL be backed by ripgrep subprocess (`rg --json -n --no-require-git --glob <glob> -- <pattern> <root>`, with the `--` separator isolating the pattern so it is never parsed as a flag; note `--json` combined with `--files` is an error, so the two tools use distinct command shapes). Exit codes SHALL be mapped per `Docs/ripgrepDoc.md` section 4: exit 0 (at least one match) and exit 1 (no match — a normal empty result, SHALL return an empty match list, NOT an error) are successful; exit 2 (error, covering both regex errors and soft errors such as unreadable files) SHALL be mapped by inspecting stderr: regex parse errors → `{"ok":false,"error":"invalid regex: ..."}`; other errors → `{"ok":false,"error":"search failed: <stderr summary>"}`. The subprocess SHALL be terminated after a 30s timeout, and missing rg SHALL return the same install guidance as `glob_file`. When the response is truncated, it SHALL additionally state how many matches it did return and give one copyable way to get the rest (a larger `max_results` value, or narrowing `pattern` / `glob`) — `"truncated":true` alone SHALL NOT be the only signal.

#### Scenario: Find symbol references
- **WHEN** `grep_file` is called with `{"pattern": "request_mutex"}`
- **THEN** every matching line across the workspace is returned as `path:line:text` with its line number

#### Scenario: Glob-filtered search
- **WHEN** `grep_file` is called with `{"pattern": "TODO", "glob": "sidecar/src/*.cpp"}`
- **THEN** only `sidecar/src/*.cpp` files are searched for matches

#### Scenario: Case-insensitive search
- **WHEN** `grep_file` is called with `{"pattern": "TODAY", "ignore_case": true}`
- **THEN** matches include `today`, `Today`, and `TODAY`

#### Scenario: Invalid regex error
- **WHEN** `grep_file` is called with an invalid regular expression
- **THEN** the response SHALL be `{"ok":false}` with an error naming the regex problem (rg exit code 2)

#### Scenario: Pattern starting with dash is literal
- **WHEN** `grep_file` is called with `{"pattern": "-foo"}`
- **THEN** the pattern is treated as a literal search pattern, not a flag (the `--` separator isolates it)

#### Scenario: Glob with path traversal rejected
- **WHEN** `grep_file` is called with a `glob` containing a `..` path segment or an absolute path
- **THEN** the request SHALL be rejected before subprocess invocation
- **AND** a `glob` whose `..` is inside a single filename segment (e.g. `a..b.txt`) SHALL NOT be rejected

#### Scenario: Default and explicit search root
- **WHEN** `grep_file` is called
- **THEN** the optional `root` SHALL select a local directory inside or outside the workspace. Relative roots resolve against the workspace, and omission keeps the workspace default

#### Scenario: Result truncation
- **WHEN** more matches exist than `max_results`
- **THEN** the response SHALL contain at most `max_results` entries and include `"truncated":true`
- **NOTE** with `--json` output the stream always ends with a `summary` message (never a bare EOF at the max_results+1 boundary — `Docs/ripgrepDoc.md` section 1); truncation SHALL be determined by message type: after collecting `max_results` match messages, keep reading — if the next message is another `match`, truncate with `"truncated":true`; if the next message is `summary` (or the stream ends), report exactly `max_results` without truncation (no false `truncated:true` when the total is exactly `max_results`)

#### Scenario: No matches is success
- **WHEN** `grep_file` is called with a pattern that matches nothing (rg exit code 1)
- **THEN** the response SHALL be `{"ok":true}` with an empty match list — NOT an error (exit 1 is a normal no-match result per `Docs/ripgrepDoc.md` section 4)

#### Scenario: Subprocess timeout
- **WHEN** the rg subprocess does not complete within 30s
- **THEN** the subprocess SHALL be terminated and the response SHALL be `{"ok":false}` with a timeout error

#### Scenario: 截断时给出条数与取回入口
- **WHEN** `grep_file` 的结果被 `max_results` 截断
- **THEN** 返回文本 SHALL 同时含本次返回多少条、以及一个可照抄的取回写法（把 `max_results` 调大，或收窄 `pattern` / `glob`）；只回 `"truncated":true` SHALL 算不满足本场景
- **AND** 返回文本 SHALL NOT 声称"总共多少条" —— C++ 侧收满 `max_results` 就掐断了搜索进程，此刻拿到的条数**就是**已收集的条数，写成 `showing 3 of 3` 等于编一个总数

### Requirement: Search tools registration

The `glob_file` and `grep_file` tools SHALL be registered independently of search-provider configuration. They SHALL appear for an Agent when that Agent's resolved configuration includes them, alongside the other file tools allowed by that configuration; they SHALL NOT be sent to an Agent whose resolved configuration excludes them. Their descriptions SHALL state the optional root and root-relative paths, the glob syntax, and the result limits.

#### Scenario: 两个工具与搜索配置无关但受模板约束
- **WHEN** 界面把工具清单交给模型（无论搜索后端配没配），且 Agent 的实例生效配置包含 `glob_file` 与 `grep_file`
- **THEN** 清单里 SHALL 同时含 `glob_file` 与 `grep_file`；把搜索配置整个去掉 SHALL NOT 让它们消失

#### Scenario: 模板未允许的工具不出现
- **WHEN** 一个 Agent 的实例生效配置不包含 `glob_file` 或 `grep_file`
- **THEN** 未包含的工具 SHALL NOT 出现在该 Agent 的请求工具定义里，不影响其它允许这些工具的 Agent

### Requirement: `grep_file` 多文件匹配结果按路径确定性排序

`grep_file` 在调用 `rg --json` 检索工作区时 SHALL 传入 `--sort path`，确保对相同工作区与相同查询的多次调用始终按路径升序返回稳定一致的文件与匹配顺序，不再受多线程遍历竞态影响。

#### Scenario: 多文件命中按路径升序稳定返回

- **WHEN** 在包含多个匹配文件的工作区中重复调用 `grep_file`
- **THEN** 返回的匹配条目 SHALL 按相对路径升序排列，且多次调用的文件与行顺序完全一致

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

### Requirement: `grep_file` 与 `glob_file` 兼容 `path` 目录别名与单行截断

宿主在派发 `grep_file` 与 `glob_file` 时 SHALL 在未提供 `root` 但提供了非空字符串 `path` 时将其规范化为 `root`（同时传入且值冲突时返回明确输入错误，禁止静默忽略 `path` 退回搜索整个工作区），并同步更新工作证据的搜索目录记录。Sidecar `grep_file` SHALL 对单条超长匹配行执行 UTF-8 安全长度截断，保留文件路径、行号、前后可读文本、明确省略提示与 `line_truncated: true`，防止单行内嵌 Base64 或压缩代码导致数 MB 单条结果。

#### Scenario: 传入 `path` 搜索子目录且命中超长单行文本

- **WHEN** 模型调用 `grep_file` 传入 `{"path": "sub/dir", "pattern": "RTV"}` 且目录内包含数十万字符的纯文本超长行（如 ASCII FBX / 压缩 JS）
- **THEN** 搜索严格限定在 `sub/dir` 内（不扫描兄弟目录），命中超长行时返回含正确 `path`、`line` 与 `line_truncated: true` 的有界文本，不返回数 MB 完整单行

