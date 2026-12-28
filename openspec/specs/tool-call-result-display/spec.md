# tool-call-result-display Specification

## Purpose
定义工具调用卡片（`ToolCallCard`）如何展示一次调用的结果：结构化结果、折叠与展开、差异区块、标题与省略提示。
## Requirements
### Requirement: Structured result model
The system SHALL provide a `ResultSection` / `ResultItem` model in `ToolCallActivity` that stores search results as a structured list, enabling per-item rendering in the UI.

#### Scenario: web_search populates resultSections
- **WHEN** a web_search tool call completes successfully with multi-provider results
- **THEN** `ToolCallActivity.resultSections` SHALL contain one `ResultSection` per provider, each with a label (provider name), and `ResultItem` entries for each search result with title, url, and content fields

#### Scenario: resultSections is null for non-structured tools
- **WHEN** a tool call that is NOT web_search or web_fetch completes (e.g., read_file, list_dir, get_current_time)
- **THEN** `ToolCallActivity.resultSections` SHALL be null, and UI SHALL fall back to the existing string-based display

#### Scenario: Serialization round-trip preserves structured data
- **WHEN** a `ToolCallActivity` with `resultSections` is serialized to JSON and deserialized back
- **THEN** all `ResultSection` labels, item titles, URLs, and content SHALL be preserved

#### Scenario: Backward compatible deserialization — missing resultSections
- **WHEN** a `ToolCallActivity` JSON without `resultSections` field is deserialized
- **THEN** `resultSections` SHALL be null without error

#### Scenario: Backward compatible deserialization — name key fallback
- **WHEN** a `ToolCallActivity` JSON uses `name` (legacy API key) instead of `toolName` (canonical key)
- **THEN** `fromJson` SHALL accept `name` as fallback, setting `toolName` to `json['toolName'] ?? json['name'] ?? 'unknown'`

#### Scenario: Empty search results
- **WHEN** a web_search tool call completes successfully but returns zero results (empty results map or all providers returned no items)
- **THEN** `ToolCallActivity.resultSections` SHALL be an empty list `[]`, and the UI SHALL display "No results found"

#### Scenario: Provider-level error
- **WHEN** a web_search tool call completes with one provider returning an error (e.g., timeout) and another returning results
- **THEN** the failed provider's `ResultSection` SHALL have `error` set and `items` empty; the successful provider's `ResultSection` SHALL have `items` populated

### Requirement: Executing state display
The system SHALL show a spinner and "Executing..." label while a tool call is in progress, and SHALL hide the result area entirely during execution.

#### Scenario: Card shows spinner during execution
- **WHEN** a tool call has status `ToolCallStatus.executing`
- **THEN** the card SHALL render a circular progress indicator and "Executing..." label in the header, and SHALL NOT render any result content (collapsed or expanded)

#### Scenario: Executing state transitions to done
- **WHEN** a tool call transitions from executing to done
- **THEN** the spinner SHALL be replaced by a check icon and "Done" label, and the result area SHALL appear in collapsed state

### Requirement: Collapsed state shows minimal summary
The system SHALL display a one-line summary when the tool call card is collapsed, showing the result count without revealing individual search results.

#### Scenario: Collapsed card for multi-provider search
- **WHEN** a web_search card has structured results with 3 providers totaling 15 items, and the card is in collapsed state
- **THEN** the collapsed body SHALL display a single line like "3 providers, 15 results" without any result titles, URLs, or content

#### Scenario: Collapsed card for single-provider search
- **WHEN** a web_search card has results from 1 provider with 5 items, and the card is in collapsed state
- **THEN** the collapsed body SHALL display "5 results" or equivalent succinct summary without per-item details

#### Scenario: Collapsed card for empty results
- **WHEN** a web_search card has an empty `resultSections` list `[]`
- **THEN** the collapsed body SHALL display "No results found"

#### Scenario: Collapsed card for fallback (no structured data)
- **WHEN** a tool call card has null `resultSections` and is collapsed
- **THEN** the card SHALL display the existing `resultPreview` string behavior (truncated to 300 chars)

### Requirement: Expanded state shows all results
The system SHALL render all search results as individual items when the tool call card is expanded, with each item displaying its title, URL, and content snippet.

#### Scenario: Expanded card renders all result items
- **WHEN** a web_search card with 15 result items across providers is expanded
- **THEN** all 15 result items SHALL be rendered, each showing title, URL, and a content preview (max 200 characters)

#### Scenario: Expanded card shows provider grouping
- **WHEN** a web_search card with results from multiple providers is expanded
- **THEN** results SHALL be visually grouped by provider with section headers showing the provider name and item count

#### Scenario: Expanded card shows provider error
- **WHEN** a provider's `ResultSection` has a non-null `error` field
- **THEN** the section header SHALL display the provider name with an error indicator (e.g., "search-prime — ERROR"), and the error message SHALL be shown in place of result items

#### Scenario: Expanded card for web_fetch
- **WHEN** a web_fetch card is expanded
- **THEN** the fetched page title (if available) SHALL be displayed as the result item title, the URL SHALL be displayed as a clickable link, and the markdown content SHALL be displayed as the result body

### Requirement: URL click interaction
The system SHALL render result URLs as clickable elements that open the link in the system's default web browser.

#### Scenario: Click a search result URL
- **WHEN** user clicks/taps a result URL in the expanded tool call card
- **THEN** the system SHALL open that URL in the default external browser via url_launcher

#### Scenario: URL visually indicates clickability
- **WHEN** a result URL is displayed in the expanded card
- **THEN** the URL SHALL be visually distinct from plain text (e.g., color accent, underline, or link icon)

### Requirement: edit_file card shows the applied diff

Inside the **expanded** result area, when a settled `edit_file` tool call carries a non-empty `hunks` list, the card SHALL render a diff block in place of the plain result text. Each hunk SHALL render its start line number (`第 N 行`), then its removed text as one line per line prefixed with `-`, then its added text as one line per line prefixed with `+`. Removed lines and added lines SHALL be visually distinguishable from each other and from body text (distinct foreground and/or background color).

While the card is **collapsed**, its body SHALL keep today's behavior (the one-line `resultPreview`); the diff block SHALL NOT be rendered in the collapsed body, so the existing requirement "collapsed card with no structured data shows resultPreview" stays true.

This diff block replaces the plain string fallback **only** for an `edit_file` result that carries `hunks`; every other tool (and any `edit_file` result without `hunks`) keeps the existing string-based display.

Inside the expanded diff block the card SHALL display at most **12** content lines by default (用户在本次对话中选定，2026-10-18); line-number rows SHALL NOT count toward that limit. When the flattened diff exceeds 12 lines, the remaining lines SHALL be collapsed behind a marker that states the exact number hidden (`还有 N 行未显示，点击展开`), and activating the marker SHALL reveal every remaining line. The card SHALL NOT drop diff lines without such a marker.

#### Scenario: Small edit renders in full

- **WHEN** an `edit_file` call succeeds with one hunk whose removed and added text total 4 lines, and the result area is expanded
- **THEN** the card SHALL show the line number, those 4 lines with `-`/`+` prefixes, and no collapse marker

#### Scenario: Collapsed card does not render the diff

- **WHEN** an `edit_file` result with hunks is displayed while the result area is collapsed
- **THEN** the body SHALL show the one-line result text and SHALL NOT contain any `第 N 行` row

#### Scenario: Large edit collapses with an exact count

- **WHEN** the flattened diff totals 30 content lines in the expanded result area
- **THEN** the card SHALL show the first 12 content lines and a marker reading `还有 18 行未显示，点击展开`

#### Scenario: Expanding reveals everything

- **WHEN** the user activates the collapse marker
- **THEN** all remaining diff lines SHALL be shown and the marker SHALL disappear

#### Scenario: Multiple hunks are separated and ordered

- **WHEN** a call succeeds with three hunks at lines 3, 40 and 88
- **THEN** the expanded card SHALL render them in that order, each introduced by its own line-number row

#### Scenario: No hunks falls back to the text result

- **WHEN** a settled `edit_file` call has no `hunks` (an older session record, or a failed call)
- **THEN** the card SHALL render the existing string result exactly as before, with no diff block and no collapse marker

### Requirement: edit_file and write_file card titles show only the path

The collapsed and expanded header of an `edit_file` or `write_file` card SHALL show the tool name and the target path only (`edit_file(<路径>)` / `write_file(<路径>)`). The full argument list SHALL NOT be joined into the title. For a settled `edit_file` call carrying `hunks`, the title SHALL additionally show `+N/−M`, where N is the total number of added lines and M the total number of removed lines across all hunks; it SHALL NOT be shown when `hunks` is empty or absent.

#### Scenario: Title shows the path rather than every argument

- **WHEN** an `edit_file` call is displayed with `path`, `edits` (containing long `old_text`/`new_text` strings) as arguments
- **THEN** the title SHALL read `edit_file(<路径>)` and SHALL NOT contain the replacement texts

#### Scenario: Line totals appear once settled

- **WHEN** a settled `edit_file` call has hunks adding 3 lines and removing 1
- **THEN** the title SHALL show `+3/−1`

#### Scenario: Other tools keep their existing title

- **WHEN** a `read_file`, `list_dir`, `glob_file`, `grep_file`, `run_command`, `web_search`, or `web_fetch` card is displayed
- **THEN** its title SHALL be unchanged from the current behavior

### Requirement: edit hunks survive persistence and reload

`ToolCallActivity` SHALL carry an optional `hunks` list of `{start_line, old_text, new_text}` and SHALL serialize it into the stored tool-call JSON. Deserializing a record that lacks `hunks` SHALL yield an empty/absent value without error, and deserializing one that carries it SHALL restore every field so a reopened session renders the same diff block.

#### Scenario: Round trip preserves hunks

- **WHEN** a `ToolCallActivity` with two hunks is serialized with `toJson` and read back with `fromJson`
- **THEN** both hunks SHALL be restored with identical `start_line`, `old_text` and `new_text`

#### Scenario: Old records still load

- **WHEN** a stored tool-call JSON produced before this change (no `hunks` key) is deserialized
- **THEN** `fromJson` SHALL succeed and the card SHALL fall back to the text result

#### Scenario: Reopened session still shows the diff

- **WHEN** a session containing a persisted `edit_file` activity with hunks is reopened
- **THEN** the card SHALL render the diff block with the same line numbers and texts as when the call happened

### Requirement: Model-facing edit result names the changed lines

A successful `edit_file` call SHALL give the model a result text that names the changed line numbers. The text SHALL be composed, in order, of: `Edited <路径> (N replacements)`, then the existing optional `— matched with <matched_with>` segment (present exactly when the sidecar reported `matched_with`), then ` — 第 X、Y 行`, with X/Y taken from the hunks' `start_line` in ascending order and duplicates removed. When the response carries no usable `hunks` (older sidecar, or the oversized-hunks omission), the text SHALL be byte-identical to the pre-change text (including the optional `— matched with …` segment). Error texts SHALL NOT be rewritten: the `error` string produced by the sidecar is passed through to the model unchanged.

The line-number list SHALL itself be bounded: when it would exceed **8000 characters** (the repository's existing `kToolResultElisionThreshold`, reused rather than a new number), the text SHALL list only the leading entries and then state the exact total and where the full list lives — `共 N 处改动，其余行号见卡片`. The list SHALL NOT be cut without that statement.

#### Scenario: Success text names the lines

- **WHEN** `edit_file` succeeds with hunks whose `start_line` values are 12 and 40, and no normalization was used
- **THEN** the model-facing result text SHALL be `Edited <路径> (N replacements) — 第 12、40 行`

#### Scenario: Normalized match keeps its segment before the line numbers

- **WHEN** `edit_file` succeeds through whitespace normalization (`matched_with` present) with a hunk at line 7
- **THEN** the text SHALL read `Edited <路径> (N replacements) — matched with <matched_with> — 第 7 行`

#### Scenario: No hunks keeps the old wording

- **WHEN** the response carries no usable `hunks` (an older sidecar, or the oversized-hunks omission)
- **THEN** the model-facing result text SHALL equal the pre-change text byte-for-byte (with the optional `— matched with …` segment when the sidecar reported one), with no line numbers

#### Scenario: A huge line list is bounded and states the total

- **WHEN** a successful edit produces so many hunks that listing every `start_line` would exceed 8000 characters
- **THEN** the text SHALL contain the exact total (`共 N 处改动`) and the pointer `其余行号见卡片`, and SHALL NOT contain thousands of comma-separated line numbers

#### Scenario: Error text is passed through unchanged

- **WHEN** the sidecar returns `{"ok":false,"code":"stale","error":"cannot edit \"a.txt\": file changed since it was read; read it again before editing"}`
- **THEN** the model SHALL see that English sentence verbatim, and the card status SHALL be `error`

### Requirement: Persisted hunks do not change the context estimate

The stored `toolCallsJson` feeds the context estimator (`rust/core-host/src/native/chat/model.rs` / `compaction_plan.rs`) and the occupancy readout's raw-span accumulation. Both SHALL exclude the `hunks` array and the oversized-omission marker, so a large edit cannot inflate the reported occupancy or trigger compaction early.

#### Scenario: Estimation ignores hunks

- **WHEN** the same assistant message with the same `edit_file` tool call is estimated once with a large `hunks` array and once without it
- **THEN** both estimates SHALL be equal

#### Scenario: Occupancy readout is unaffected

- **WHEN** a session performs an edit that produces a 200-line diff
- **THEN** the reported context occupancy (including the raw-span portion) and the compaction decision SHALL be the same as if the result carried no `hunks`

### Requirement: Requests never carry edit hunks

The live request path SHALL build each `tool_use` block from the same four fields the replay path uses (`type`, `id`, `name`, `input`), so that the per-call activity fields — including `hunks`, `result` and `resultPreview` — are never serialized into a request body. A `hunks` array as large as the 1MB cap SHALL therefore never reach the model service.

#### Scenario: Second request in the same tool round carries no hunks

- **WHEN** an `edit_file` call in a tool round produced hunks and the same round issues another request
- **THEN** the serialized `tool_use` block for that call SHALL contain only `type`, `id`, `name` and `input`

#### Scenario: Live and replay produce the same tool_use block

- **WHEN** the same stored tool call is sent live and replayed through `_buildApiMessages`
- **THEN** both `tool_use` blocks SHALL have the same four keys and the same values

### Requirement: Oversized diffs are visibly omitted on the card

When `edit_file` succeeds but the sidecar omitted `hunks` because they exceeded the size cap, the card SHALL state that the diff was omitted and why, together with the exact number of applied replacements (`diff 未显示：改动过大（N 处改动）`). The card SHALL NOT look identical to a call that simply had no changes to show.

#### Scenario: Omission is visible

- **WHEN** a settled `edit_file` result carries the oversized-omission marker and `replacements: 3`
- **THEN** the card SHALL show the omission sentence containing `3 处改动`, and SHALL NOT render an empty diff block

#### Scenario: Cards without the marker show nothing extra

- **WHEN** a settled `edit_file` result has hunks (or is an older record with neither hunks nor the marker)
- **THEN** the card SHALL NOT show the omission sentence

### Requirement: read_image card shows the image

A `read_image` tool activity SHALL carry a structured image field alongside its text result whose only key is `path` — `{"path":"<absolute path>"}`. This field SHALL be persisted inside `tool_calls` JSON next to `result` / `hunks` and SHALL survive reload (same persistence contract as the edit hunks). Width / height / media type / byte count MUST NOT be persisted — the database stores paths only (see `session-persistence`), so the card reads them from the already-persisted `result` envelope (which contains `image/png image, 800x600 px, 12345 bytes`) and falls back to reading the file header when the envelope cannot be parsed.

The card SHALL render:

- title: `read_image` plus the path only (no metadata in the title);
- collapsed body: a thumbnail of that image plus one metadata line `image/png · 800×600 · 12345 字节`;
- expanded body: the text envelope in full, then the same image at full size.

Both the thumbnail and the full-size image SHALL be constrained by explicit bounds: width ≤ 600 and height ≤ 400 (consistent with the Web chat image/tool-card layout constraints in `web/src/components/`).

When the file is missing the card SHALL show the text `[图片已丢失：<path>]` instead of the image and MUST NOT throw.

#### Scenario: Collapsed card already shows the image
- **WHEN** a finished `read_image` card is displayed without expanding it
- **THEN** an `Image.file` for that path is present in the card's collapsed subtree, together with the metadata line

#### Scenario: Expanded card shows the envelope
- **WHEN** the card is expanded
- **THEN** the `<path>` / `<type>image</type>` envelope text is visible

#### Scenario: Image survives reload
- **WHEN** a session containing a `read_image` round is reloaded from the database
- **THEN** the card again renders the image thumbnail, driven by the persisted `path` field in `tool_calls`, and the metadata line still shows the dimensions parsed from the persisted `result`

#### Scenario: Persisted activity holds no metadata
- **WHEN** the `tool_calls` JSON of a finished `read_image` round is read back from the database
- **THEN** its `image` object has exactly one key, `path`, and contains none of `width` / `height` / `media_type` / `bytes`

#### Scenario: Image is bounded
- **WHEN** a card renders a 4000×3000 screenshot
- **THEN** the rendered image widget's constraints have `maxWidth <= 600` and `maxHeight <= 400`

#### Scenario: Missing file degrades visibly
- **WHEN** the image file has been deleted before the card renders
- **THEN** the card shows `[图片已丢失：<path>]` and does not throw

### Requirement: Image results do not inflate the request or the estimate twice

The persisted `image` field on a tool activity SHALL NOT appear in the assistant `tool_use` blocks sent to the provider (only its `type` / `id` / `name` / `input` do), and the context estimator SHALL account for the image as exactly 1024 tokens — not as the base64 payload it will become at send time.

#### Scenario: Request body has no tool activity image field
- **WHEN** a request is built for the turn following a `read_image` call
- **THEN** the assistant `tool_use.input` for that call contains only the parameters the model supplied, with no `image` / `width` / `bytes` keys added by the activity

#### Scenario: Estimator counts the image once
- **WHEN** a session holds one `read_image` round with one image
- **THEN** the estimated token total exceeds the same session without that image by exactly 1024

### Requirement: Web 工具结果可直接核对
Web SHALL 使用结果中的 hunks、resultSections 和图片引用展示增删、可打开的 HTTP(S) 来源与可放大的缩略图。图片只读已经授权的工具结果或会话绑定引用，旧记录字段缺失时展示可用内容。MCP 文本默认解包，原始响应可查。命令工具 SHALL 区分调度完成、非零退出及超时，无内容的输出流不展示无用引用。

#### Scenario: 结构化结果与历史
- **WHEN** 成功编辑含差异、搜索结果有来源、读取图片后重开会话
- **THEN** 编辑卡可见行号和加减行，搜索标题可打开，图片可放大；文件已移除时显示清晰原因

#### Scenario: 命令退出与兼容
- **WHEN** 命令返回 7、执行超时或旧记录只有原始文本
- **THEN** 有状态依据时标题指明退出码或超时，旧数据仍能查原始结果，界面不从任意消息路径读取系统文件

### Requirement: 命令类工具卡清晰标注执行后端归属与工作目录

聊天界面渲染命令类工具调用（内置 `run_command`、应用桥 `mcp:aliasagent/run_command` 与外部原生 `command`）时，工具卡 SHALL 向用户清晰标注实际执行后端及工作区约束差异（区分受工作区范围约束的内置/应用桥命令与不受工作区限制的外部原生命令），并在调用参数包含执行目录时（兼容顶层 `cwd`、`workdir` 以及应用桥嵌套 `arguments.cwd`、`arguments.workdir`）直观展示实际执行目录，同时保持对既有历史消息记录的只读兼容。

#### Scenario: 三类命令工具卡展示各自后端标注与执行目录

- **WHEN** 聊天流分别渲染一次带 `workdir` 的内置 `run_command` 调用、一次带嵌套 `arguments.workdir` 的 `mcp:aliasagent/run_command` 调用以及一次带 `cwd` 的 Codex 原生 `command` 调用
- **THEN** 工具卡 SHALL 分别显示「内置命令 · 工作区范围」、「应用桥命令 · 工作区范围」与「Codex 原生命令 · 不受工作区限制」后端标识，并均展示对应的执行目录路径

