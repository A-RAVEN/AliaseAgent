## ADDED Requirements

### Requirement: Group chat renders GFM Markdown tables and preserves single line breaks
`ChatMarkdown` SHALL parse and render GitHub Flavored Markdown tables inside a horizontally scrollable wrapper without enabling GFM autolink-literals (so Chinese punctuation adjacent to bare URLs and file references continues to be parsed cleanly by `detectBareReferences`). Group chat public messages rendered via `PublicImageMessage` and `ChatMarkdown` SHALL preserve single line breaks without collapsing rows into inline pipe-delimited text or breaking clickable file/URL reference previews inside cells.

#### Scenario: Markdown table with file references and Chinese-punctuation URLs renders cleanly in group chat
- **WHEN** a group public message contains a GFM pipe table (`| 文件 | 结论 |` with a header separator row and file paths inside cells), bare URLs followed by Chinese punctuation (`。`, `）`), and multi-line text separated by single newlines
- **THEN** the rendered DOM contains a `<table>` with `<thead>` and `<tbody>` rows, preserves clickable file-reference chips inside table cells, excludes trailing Chinese punctuation from bare URLs, and preserves single line breaks via `<br>` without altering raw stored message text
