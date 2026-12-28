# file-search

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-ee81706493da5bc0.a76e9ac5a34c2575 Find files by extension

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` is called with `{"pattern": "rust/**/*.rs"}`
- **THEN** all matching `.rs` files under `rust/` are returned as relative paths, including nested directories
- **NOTE** the `**` (across directories) semantics are UNVERIFIED in `Docs/ripgrepDoc.md` (inferred from gitignore-style globs, same as `?`); live confirmation is required during implementation, and any discrepancy SHALL be reported to the user before adjusting this acceptance criterion

### S-a57a22acda78c511.e0805f6234eefe57 Pattern without slash does not traverse segments

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` is called with `{"pattern": "foo"}` and a file `foo/bar` exists
- **THEN** `foo/bar` is NOT returned (per ripgrep man page: "`foo/bar` does not match the glob `foo`"); matching subdirectories requires an explicit `foo/**` pattern

### S-c4d05211f0db70ab.568b89ceaf194131 Question mark matches single character

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` is called with `{"pattern": "test/??_*"}`
- **THEN** only files whose name starts with two arbitrary characters followed by `_` match
- **NOTE** this scenario's semantics are UNVERIFIED in `Docs/ripgrepDoc.md` (inferred from gitignore-style globs); live confirmation is required during implementation. If actual rg behavior differs from this scenario, the implementation SHALL record the discrepancy and report it to the user — adjusting this acceptance criterion requires explicit user approval (per project rules)

### S-c292bbfe41b45731.49bf39b647e7e96a Glob negation

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` is called with a single pattern string beginning with `!` (e.g. `{"pattern": "!**/*.log"}`)
- **THEN** files matching the negated glob are excluded (single-pattern form only; the tool signature takes one pattern string, so multi-glob "later globs override earlier ones" precedence is NOT expressible through this tool — `Docs/ripgrepDoc.md` section 2)

### S-224813ea32bcc434.eed16eee5861349a Default and explicit search root

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` is called
- **THEN** the optional `root` SHALL select a local directory inside or outside the workspace. Relative roots resolve against the workspace, and omission keeps the workspace default

### S-4f18c8f81db28b33.e4c79243871fdb93 Result truncation

**glob_file pattern-based file lookup** · 主规格

- **WHEN** more matches exist than `max_results`
- **THEN** the response SHALL contain at most `max_results` entries and include `"truncated":true`
- **NOTE** the implementation SHALL determine truncation by attempting to read one additional entry beyond `max_results` (if the total count is exactly `max_results`, no truncation is reported — avoiding a false `truncated:true` when the process is stopped at the limit)

### S-66bcb5f5ce45c0f3.6c1b99254154617a Path traversal rejected

**glob_file pattern-based file lookup** · 主规格

- **WHEN** the pattern contains a `..` path segment or is an absolute path
- **THEN** the request SHALL be rejected before subprocess invocation
- **AND** a pattern whose `..` is inside a single filename segment (e.g. `a..b.txt`) SHALL NOT be rejected

### S-26848115727f2091.ea580f1e437006fc No files matched is success

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` matches nothing (rg exit code 1)
- **THEN** the response SHALL be `{"ok":true}` with an empty list — NOT an error (exit 1 is a normal no-match result per `Docs/ripgrepDoc.md` section 4)

### S-22d7d49d5b291b53.bc58e18ade65092c Subprocess timeout

**glob_file pattern-based file lookup** · 主规格

- **WHEN** the rg subprocess does not complete within 30s
- **THEN** the subprocess SHALL be terminated and the response SHALL be `{"ok":false}` with a timeout error

### S-46f14a9d1106d075.db2d16ae206dc9d2 rg missing

**glob_file pattern-based file lookup** · 主规格

- **WHEN** ripgrep binary is not found
- **THEN** the response SHALL be `{"ok":false, "error":"..."}` explaining that ripgrep is required and how to install it

### S-6b24e4388f85141a.8fe7be851c328d82 截断时给出条数与取回入口

**glob_file pattern-based file lookup** · 主规格

- **WHEN** `glob_file` 的结果被 `max_results` 截断
- **THEN** 返回文本 SHALL 同时含本次返回了多少条、以及一个可照抄的取回写法（把 `max_results` 调大）；只回 `"truncated":true` SHALL 算不满足本场景

### S-b8dfcfa2a7ef79cd.e49e28008937b302 Find symbol references

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with `{"pattern": "request_mutex"}`
- **THEN** every matching line across the workspace is returned as `path:line:text` with its line number

### S-828eb157fd2ef9f1.a0fc2df3b61940d8 Glob-filtered search

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with `{"pattern": "TODO", "glob": "sidecar/src/*.cpp"}`
- **THEN** only `sidecar/src/*.cpp` files are searched for matches

### S-3111c7e772ce6ccb.76708c83be02bb34 Case-insensitive search

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with `{"pattern": "TODAY", "ignore_case": true}`
- **THEN** matches include `today`, `Today`, and `TODAY`

### S-6a6bcb695b07868f.c047c83e74e4ab6c Invalid regex error

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with an invalid regular expression
- **THEN** the response SHALL be `{"ok":false}` with an error naming the regex problem (rg exit code 2)

### S-4ae2b2e59e8667fc.1f3624077b664655 Pattern starting with dash is literal

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with `{"pattern": "-foo"}`
- **THEN** the pattern is treated as a literal search pattern, not a flag (the `--` separator isolates it)

### S-504942706eb7f2f6.1b3fd1c2f828c271 Glob with path traversal rejected

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with a `glob` containing a `..` path segment or an absolute path
- **THEN** the request SHALL be rejected before subprocess invocation
- **AND** a `glob` whose `..` is inside a single filename segment (e.g. `a..b.txt`) SHALL NOT be rejected

### S-cd97d0132914548a.c70d1861a9bf7607 Default and explicit search root

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called
- **THEN** the optional `root` SHALL select a local directory inside or outside the workspace. Relative roots resolve against the workspace, and omission keeps the workspace default

### S-d3e0c265f6176297.8deb7f845b5e4823 Result truncation

**grep_file regex content search** · 主规格

- **WHEN** more matches exist than `max_results`
- **THEN** the response SHALL contain at most `max_results` entries and include `"truncated":true`
- **NOTE** with `--json` output the stream always ends with a `summary` message (never a bare EOF at the max_results+1 boundary — `Docs/ripgrepDoc.md` section 1); truncation SHALL be determined by message type: after collecting `max_results` match messages, keep reading — if the next message is another `match`, truncate with `"truncated":true`; if the next message is `summary` (or the stream ends), report exactly `max_results` without truncation (no false `truncated:true` when the total is exactly `max_results`)

### S-deaf9c5cab971706.942cffe68ba78c68 No matches is success

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` is called with a pattern that matches nothing (rg exit code 1)
- **THEN** the response SHALL be `{"ok":true}` with an empty match list — NOT an error (exit 1 is a normal no-match result per `Docs/ripgrepDoc.md` section 4)

### S-a1e9be52ade25d4b.bc58e18ade65092c Subprocess timeout

**grep_file regex content search** · 主规格

- **WHEN** the rg subprocess does not complete within 30s
- **THEN** the subprocess SHALL be terminated and the response SHALL be `{"ok":false}` with a timeout error

### S-afe7eb40e53c54c9.32e2fca66c602662 截断时给出条数与取回入口

**grep_file regex content search** · 主规格

- **WHEN** `grep_file` 的结果被 `max_results` 截断
- **THEN** 返回文本 SHALL 同时含本次返回多少条、以及一个可照抄的取回写法（把 `max_results` 调大，或收窄 `pattern` / `glob`）；只回 `"truncated":true` SHALL 算不满足本场景
- **AND** 返回文本 SHALL NOT 声称"总共多少条" —— C++ 侧收满 `max_results` 就掐断了搜索进程，此刻拿到的条数**就是**已收集的条数，写成 `showing 3 of 3` 等于编一个总数

### S-19fb1cc174f900ba.83053f455be3f64c 两个工具与搜索配置无关但受模板约束

**Search tools registration** · 主规格

- **WHEN** 界面把工具清单交给模型（无论搜索后端配没配），且 Agent 的实例生效配置包含 `glob_file` 与 `grep_file`
- **THEN** 清单里 SHALL 同时含 `glob_file` 与 `grep_file`；把搜索配置整个去掉 SHALL NOT 让它们消失

### S-233b2627f4964c3e.7070b15779fb1fd9 模板未允许的工具不出现

**Search tools registration** · 主规格

- **WHEN** 一个 Agent 的实例生效配置不包含 `glob_file` 或 `grep_file`
- **THEN** 未包含的工具 SHALL NOT 出现在该 Agent 的请求工具定义里，不影响其它允许这些工具的 Agent

### S-00960aac3b18b427.f0206bda0864df7b 多文件命中按路径升序稳定返回

**`grep_file` 多文件匹配结果按路径确定性排序** · fix-sidecar-determinism-and-tooling-gaps (ADDED)

- **WHEN** 在包含多个匹配文件的工作区中重复调用 `grep_file`
- **THEN** 返回的匹配条目 SHALL 按相对路径升序排列，且多次调用的文件与行顺序完全一致
