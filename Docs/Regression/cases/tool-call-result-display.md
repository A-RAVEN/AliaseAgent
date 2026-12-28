# tool-call-result-display

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-c4aa7387ea9453b3.f6780e6a8f84a9c9 web_search populates resultSections

**Structured result model** · 主规格

- **WHEN** a web_search tool call completes successfully with multi-provider results
- **THEN** `ToolCallActivity.resultSections` SHALL contain one `ResultSection` per provider, each with a label (provider name), and `ResultItem` entries for each search result with title, url, and content fields

### S-e6cb7d1ceb3a12e6.bd3500fb73027034 resultSections is null for non-structured tools

**Structured result model** · 主规格

- **WHEN** a tool call that is NOT web_search or web_fetch completes (e.g., read_file, list_dir, get_current_time)
- **THEN** `ToolCallActivity.resultSections` SHALL be null, and UI SHALL fall back to the existing string-based display

### S-e47cba8b84506a74.968dafb1f98c0441 Serialization round-trip preserves structured data

**Structured result model** · 主规格

- **WHEN** a `ToolCallActivity` with `resultSections` is serialized to JSON and deserialized back
- **THEN** all `ResultSection` labels, item titles, URLs, and content SHALL be preserved

### S-c1f96b775ddd3fa0.476e399f7b138bc1 Backward compatible deserialization — missing resultSections

**Structured result model** · 主规格

- **WHEN** a `ToolCallActivity` JSON without `resultSections` field is deserialized
- **THEN** `resultSections` SHALL be null without error

### S-d0842b90558e860c.a73ce0ef7903f1ee Backward compatible deserialization — name key fallback

**Structured result model** · 主规格

- **WHEN** a `ToolCallActivity` JSON uses `name` (legacy API key) instead of `toolName` (canonical key)
- **THEN** `fromJson` SHALL accept `name` as fallback, setting `toolName` to `json['toolName'] ?? json['name'] ?? 'unknown'`

### S-51cbbd2920a78865.0a6cbf1ec86d6a66 Empty search results

**Structured result model** · 主规格

- **WHEN** a web_search tool call completes successfully but returns zero results (empty results map or all providers returned no items)
- **THEN** `ToolCallActivity.resultSections` SHALL be an empty list `[]`, and the UI SHALL display "No results found"

### S-b4a0265a2331ae2d.ee53fa3c705e44d7 Provider-level error

**Structured result model** · 主规格

- **WHEN** a web_search tool call completes with one provider returning an error (e.g., timeout) and another returning results
- **THEN** the failed provider's `ResultSection` SHALL have `error` set and `items` empty; the successful provider's `ResultSection` SHALL have `items` populated

### S-001f07449df9a3d6.8143755c504fbd82 Card shows spinner during execution

**Executing state display** · 主规格

- **WHEN** a tool call has status `ToolCallStatus.executing`
- **THEN** the card SHALL render a circular progress indicator and "Executing..." label in the header, and SHALL NOT render any result content (collapsed or expanded)

### S-71a93e44694a2e8a.d8117df39a160fe9 Executing state transitions to done

**Executing state display** · 主规格

- **WHEN** a tool call transitions from executing to done
- **THEN** the spinner SHALL be replaced by a check icon and "Done" label, and the result area SHALL appear in collapsed state

### S-9de3cccab021bb08.719c550a996f5bc8 Collapsed card for multi-provider search

**Collapsed state shows minimal summary** · 主规格

- **WHEN** a web_search card has structured results with 3 providers totaling 15 items, and the card is in collapsed state
- **THEN** the collapsed body SHALL display a single line like "3 providers, 15 results" without any result titles, URLs, or content

### S-72bf9853766195f6.29db8e3162f33a5b Collapsed card for single-provider search

**Collapsed state shows minimal summary** · 主规格

- **WHEN** a web_search card has results from 1 provider with 5 items, and the card is in collapsed state
- **THEN** the collapsed body SHALL display "5 results" or equivalent succinct summary without per-item details

### S-9c31a7d727ed1f52.698e20ee14be8aa8 Collapsed card for empty results

**Collapsed state shows minimal summary** · 主规格

- **WHEN** a web_search card has an empty `resultSections` list `[]`
- **THEN** the collapsed body SHALL display "No results found"

### S-e11941a9e39ce4b3.0601744d74b3eee6 Collapsed card for fallback (no structured data)

**Collapsed state shows minimal summary** · 主规格

- **WHEN** a tool call card has null `resultSections` and is collapsed
- **THEN** the card SHALL display the existing `resultPreview` string behavior (truncated to 300 chars)

### S-c435e5bc24e58b5b.ce4ac7a05f0e3e0c Expanded card renders all result items

**Expanded state shows all results** · 主规格

- **WHEN** a web_search card with 15 result items across providers is expanded
- **THEN** all 15 result items SHALL be rendered, each showing title, URL, and a content preview (max 200 characters)

### S-935d8f350a026e96.4f9ba3b9a9fdd687 Expanded card shows provider grouping

**Expanded state shows all results** · 主规格

- **WHEN** a web_search card with results from multiple providers is expanded
- **THEN** results SHALL be visually grouped by provider with section headers showing the provider name and item count

### S-8b6495dd23e36dc1.fc12428cb8b2c82a Expanded card shows provider error

**Expanded state shows all results** · 主规格

- **WHEN** a provider's `ResultSection` has a non-null `error` field
- **THEN** the section header SHALL display the provider name with an error indicator (e.g., "search-prime — ERROR"), and the error message SHALL be shown in place of result items

### S-3878cfa6b97d3a92.7b0de4dd5e45d70a Expanded card for web_fetch

**Expanded state shows all results** · 主规格

- **WHEN** a web_fetch card is expanded
- **THEN** the fetched page title (if available) SHALL be displayed as the result item title, the URL SHALL be displayed as a clickable link, and the markdown content SHALL be displayed as the result body

### S-c96b322b02966004.9adda44076e4b95b Click a search result URL

**URL click interaction** · 主规格

- **WHEN** user clicks/taps a result URL in the expanded tool call card
- **THEN** the system SHALL open that URL in the default external browser via url_launcher

### S-472fd3755e79b641.d80b5c0211470f16 URL visually indicates clickability

**URL click interaction** · 主规格

- **WHEN** a result URL is displayed in the expanded card
- **THEN** the URL SHALL be visually distinct from plain text (e.g., color accent, underline, or link icon)

### S-07a08f3dea5bbda7.1b4e38a02da53206 Small edit renders in full

**edit_file card shows the applied diff** · 主规格

- **WHEN** an `edit_file` call succeeds with one hunk whose removed and added text total 4 lines, and the result area is expanded
- **THEN** the card SHALL show the line number, those 4 lines with `-`/`+` prefixes, and no collapse marker

### S-4faff54dd8aedcba.0ae91c00f05949ef Collapsed card does not render the diff

**edit_file card shows the applied diff** · 主规格

- **WHEN** an `edit_file` result with hunks is displayed while the result area is collapsed
- **THEN** the body SHALL show the one-line result text and SHALL NOT contain any `第 N 行` row

### S-531226c4344b425e.71cf5bb4ecc2028d Large edit collapses with an exact count

**edit_file card shows the applied diff** · 主规格

- **WHEN** the flattened diff totals 30 content lines in the expanded result area
- **THEN** the card SHALL show the first 12 content lines and a marker reading `还有 18 行未显示，点击展开`

### S-696eac491ec0e0af.21a032495f9d6318 Expanding reveals everything

**edit_file card shows the applied diff** · 主规格

- **WHEN** the user activates the collapse marker
- **THEN** all remaining diff lines SHALL be shown and the marker SHALL disappear

### S-d29d62d709c54f4e.85a80f801eb31f99 Multiple hunks are separated and ordered

**edit_file card shows the applied diff** · 主规格

- **WHEN** a call succeeds with three hunks at lines 3, 40 and 88
- **THEN** the expanded card SHALL render them in that order, each introduced by its own line-number row

### S-0654056c7b92f51e.edc17e54895d1b28 No hunks falls back to the text result

**edit_file card shows the applied diff** · 主规格

- **WHEN** a settled `edit_file` call has no `hunks` (an older session record, or a failed call)
- **THEN** the card SHALL render the existing string result exactly as before, with no diff block and no collapse marker

### S-df74647e6c6841a1.6155c4275145b08f Title shows the path rather than every argument

**edit_file and write_file card titles show only the path** · 主规格

- **WHEN** an `edit_file` call is displayed with `path`, `edits` (containing long `old_text`/`new_text` strings) as arguments
- **THEN** the title SHALL read `edit_file(<路径>)` and SHALL NOT contain the replacement texts

### S-c8040c017b3f16b3.fffd4728ff3293a1 Line totals appear once settled

**edit_file and write_file card titles show only the path** · 主规格

- **WHEN** a settled `edit_file` call has hunks adding 3 lines and removing 1
- **THEN** the title SHALL show `+3/−1`

### S-f43b122f58603622.dc42c4ece1ea7df3 Other tools keep their existing title

**edit_file and write_file card titles show only the path** · 主规格

- **WHEN** a `read_file`, `list_dir`, `glob_file`, `grep_file`, `run_command`, `web_search`, or `web_fetch` card is displayed
- **THEN** its title SHALL be unchanged from the current behavior

### S-cd15a5630da5b510.35eeb3b733c87de9 Round trip preserves hunks

**edit hunks survive persistence and reload** · 主规格

- **WHEN** a `ToolCallActivity` with two hunks is serialized with `toJson` and read back with `fromJson`
- **THEN** both hunks SHALL be restored with identical `start_line`, `old_text` and `new_text`

### S-dbc387c18408fe1c.b46199f8901fa4ed Old records still load

**edit hunks survive persistence and reload** · 主规格

- **WHEN** a stored tool-call JSON produced before this change (no `hunks` key) is deserialized
- **THEN** `fromJson` SHALL succeed and the card SHALL fall back to the text result

### S-67a809e1ce78a71b.9e1ce5eb3c554c3f Reopened session still shows the diff

**edit hunks survive persistence and reload** · 主规格

- **WHEN** a session containing a persisted `edit_file` activity with hunks is reopened
- **THEN** the card SHALL render the diff block with the same line numbers and texts as when the call happened

### S-6f7ce3bae9c9930d.ca2899ab263b9147 Success text names the lines

**Model-facing edit result names the changed lines** · 主规格

- **WHEN** `edit_file` succeeds with hunks whose `start_line` values are 12 and 40, and no normalization was used
- **THEN** the model-facing result text SHALL be `Edited <路径> (N replacements) — 第 12、40 行`

### S-f61877fd4af2cf35.31f4df2fcf481729 Normalized match keeps its segment before the line numbers

**Model-facing edit result names the changed lines** · 主规格

- **WHEN** `edit_file` succeeds through whitespace normalization (`matched_with` present) with a hunk at line 7
- **THEN** the text SHALL read `Edited <路径> (N replacements) — matched with <matched_with> — 第 7 行`

### S-095ccf08db88b78e.069ad98fb8c13763 No hunks keeps the old wording

**Model-facing edit result names the changed lines** · 主规格

- **WHEN** the response carries no usable `hunks` (an older sidecar, or the oversized-hunks omission)
- **THEN** the model-facing result text SHALL equal the pre-change text byte-for-byte (with the optional `— matched with …` segment when the sidecar reported one), with no line numbers

### S-a94c583e1ea9914b.7d247ca7c5a74b51 A huge line list is bounded and states the total

**Model-facing edit result names the changed lines** · 主规格

- **WHEN** a successful edit produces so many hunks that listing every `start_line` would exceed 8000 characters
- **THEN** the text SHALL contain the exact total (`共 N 处改动`) and the pointer `其余行号见卡片`, and SHALL NOT contain thousands of comma-separated line numbers

### S-58336b2af8acde41.5f58b49b0a73ca6f Error text is passed through unchanged

**Model-facing edit result names the changed lines** · 主规格

- **WHEN** the sidecar returns `{"ok":false,"code":"stale","error":"cannot edit \"a.txt\": file changed since it was read; read it again before editing"}`
- **THEN** the model SHALL see that English sentence verbatim, and the card status SHALL be `error`

### S-4fa2dd63e6c77c7b.8c904c20575ad221 Estimation ignores hunks

**Persisted hunks do not change the context estimate** · 主规格

- **WHEN** the same assistant message with the same `edit_file` tool call is estimated once with a large `hunks` array and once without it
- **THEN** both estimates SHALL be equal

### S-b5692e3ac10583df.94264ad19ed3dc61 Occupancy readout is unaffected

**Persisted hunks do not change the context estimate** · 主规格

- **WHEN** a session performs an edit that produces a 200-line diff
- **THEN** the reported context occupancy (including the raw-span portion) and the compaction decision SHALL be the same as if the result carried no `hunks`

### S-9dd90e32cd7cc51b.210e4dc2b23cdd8c Second request in the same tool round carries no hunks

**Requests never carry edit hunks** · 主规格

- **WHEN** an `edit_file` call in a tool round produced hunks and the same round issues another request
- **THEN** the serialized `tool_use` block for that call SHALL contain only `type`, `id`, `name` and `input`

### S-cf5849df710bb442.96dfc653dffdf32a Live and replay produce the same tool_use block

**Requests never carry edit hunks** · 主规格

- **WHEN** the same stored tool call is sent live and replayed through `_buildApiMessages`
- **THEN** both `tool_use` blocks SHALL have the same four keys and the same values

### S-982bb081bf4e62f5.1bd87e644f8b26c4 Omission is visible

**Oversized diffs are visibly omitted on the card** · 主规格

- **WHEN** a settled `edit_file` result carries the oversized-omission marker and `replacements: 3`
- **THEN** the card SHALL show the omission sentence containing `3 处改动`, and SHALL NOT render an empty diff block

### S-67cf252bb387af28.c3d0c026f537b27a Cards without the marker show nothing extra

**Oversized diffs are visibly omitted on the card** · 主规格

- **WHEN** a settled `edit_file` result has hunks (or is an older record with neither hunks nor the marker)
- **THEN** the card SHALL NOT show the omission sentence

### S-659f27306e7c8b15.1419af3bd03eb1d0 Collapsed card already shows the image

**read_image card shows the image** · 主规格

- **WHEN** a finished `read_image` card is displayed without expanding it
- **THEN** an `Image.file` for that path is present in the card's collapsed subtree, together with the metadata line

### S-fefa7ea3e20ae7ac.f6cbe4e87cdcef9c Expanded card shows the envelope

**read_image card shows the image** · 主规格

- **WHEN** the card is expanded
- **THEN** the `<path>` / `<type>image</type>` envelope text is visible

### S-fac9a48d2f9c2103.d22395af0f35a468 Image survives reload

**read_image card shows the image** · 主规格

- **WHEN** a session containing a `read_image` round is reloaded from the database
- **THEN** the card again renders the image thumbnail, driven by the persisted `path` field in `tool_calls`, and the metadata line still shows the dimensions parsed from the persisted `result`

### S-687933cc87029b1d.beb6d4260bf04687 Persisted activity holds no metadata

**read_image card shows the image** · 主规格

- **WHEN** the `tool_calls` JSON of a finished `read_image` round is read back from the database
- **THEN** its `image` object has exactly one key, `path`, and contains none of `width` / `height` / `media_type` / `bytes`

### S-86dbbce363725f89.1219e3c5c42f8dab Image is bounded

**read_image card shows the image** · 主规格

- **WHEN** a card renders a 4000×3000 screenshot
- **THEN** the rendered image widget's constraints have `maxWidth <= 600` and `maxHeight <= 400`

### S-346b45f5b38eb940.cd6e4c2c269564f3 Missing file degrades visibly

**read_image card shows the image** · 主规格

- **WHEN** the image file has been deleted before the card renders
- **THEN** the card shows `[图片已丢失：<path>]` and does not throw

### S-82e714a0f9f68032.856a599433ab42af Request body has no tool activity image field

**Image results do not inflate the request or the estimate twice** · 主规格

- **WHEN** a request is built for the turn following a `read_image` call
- **THEN** the assistant `tool_use.input` for that call contains only the parameters the model supplied, with no `image` / `width` / `bytes` keys added by the activity

### S-3b60cc8950104e96.cc5cadc3364effe2 Estimator counts the image once

**Image results do not inflate the request or the estimate twice** · 主规格

- **WHEN** a session holds one `read_image` round with one image
- **THEN** the estimated token total exceeds the same session without that image by exactly 1024

### S-87c5c2356d515a22.fbd727b8759976cb 结构化结果与历史

**Web 工具结果可直接核对** · 主规格

- **WHEN** 成功编辑含差异、搜索结果有来源、读取图片后重开会话
- **THEN** 编辑卡可见行号和加减行，搜索标题可打开，图片可放大；文件已移除时显示清晰原因

### S-a3969d2a37dcc2ec.14a72e9986d9d3bf 命令退出与兼容

**Web 工具结果可直接核对** · 主规格

- **WHEN** 命令返回 7、执行超时或旧记录只有原始文本
- **THEN** 有状态依据时标题指明退出码或超时，旧数据仍能查原始结果，界面不从任意消息路径读取系统文件

### S-0092c353337d4337.9abc8890c032efbf 三类命令工具卡展示各自后端标注与执行目录

**命令类工具卡清晰标注执行后端归属与工作目录** · fix-sidecar-determinism-and-tooling-gaps (ADDED)

- **WHEN** 聊天流分别渲染一次带 `workdir` 的内置 `run_command` 调用、一次带嵌套 `arguments.workdir` 的 `mcp:aliasagent/run_command` 调用以及一次带 `cwd` 的 Codex 原生 `command` 调用
- **THEN** 工具卡 SHALL 分别显示「内置命令 · 工作区范围」、「应用桥命令 · 工作区范围」与「Codex 原生命令 · 不受工作区限制」后端标识，并均展示对应的执行目录路径
