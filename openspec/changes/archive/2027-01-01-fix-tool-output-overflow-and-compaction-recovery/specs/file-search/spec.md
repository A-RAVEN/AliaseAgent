## ADDED Requirements

### Requirement: `grep_file` 与 `glob_file` 兼容 `path` 目录别名与单行截断

宿主在派发 `grep_file` 与 `glob_file` 时 SHALL 在未提供 `root` 但提供了非空字符串 `path` 时将其规范化为 `root`（同时传入且值冲突时返回明确输入错误，禁止静默忽略 `path` 退回搜索整个工作区），并同步更新工作证据的搜索目录记录。Sidecar `grep_file` SHALL 对单条超长匹配行执行 UTF-8 安全长度截断，保留文件路径、行号、前后可读文本、明确省略提示与 `line_truncated: true`，防止单行内嵌 Base64 或压缩代码导致数 MB 单条结果。

#### Scenario: 传入 `path` 搜索子目录且命中超长单行文本

- **WHEN** 模型调用 `grep_file` 传入 `{"path": "sub/dir", "pattern": "RTV"}` 且目录内包含数十万字符的纯文本超长行（如 ASCII FBX / 压缩 JS）
- **THEN** 搜索严格限定在 `sub/dir` 内（不扫描兄弟目录），命中超长行时返回含正确 `path`、`line` 与 `line_truncated: true` 的有界文本，不返回数 MB 完整单行
