## MODIFIED Requirements

### Requirement: edit_file with exact string matching
The `edit_file` tool SHALL accept a required `edits` array of 1..N replacement pairs `{old_text, new_text, replace_all?}`, replacing the former single-pair top-level fields (`old_text`/`new_text`/`replace_all` are removed — BREAKING). Each pair's `old_text` SHALL be non-empty (empty string rejected immediately with `{"ok":false,"error":"old_text must not be empty"}`). All replacements SHALL be validated against the original file content first; if any `old_text` is absent, or matches multiple locations without `replace_all:true`, the entire request SHALL fail with zero modifications. Overlapping match ranges between different edit pairs SHALL be rejected. After all validations pass, replacements SHALL be applied in reverse order of their per-hit byte offsets in the original content (every individual hit position, not per-pair, not array order — a `replace_all` pair contributes all its hit positions) so earlier positions are unaffected. Each pair SHALL independently support `replace_all:true`. The three-tier matching (exact → whitespace-normalized → diagnostic) SHALL apply per pair. The existing protections SHALL remain in effect for the whole request: non-text files (NUL in first 512 bytes) rejected, directories rejected.

#### Scenario: Single replacement
- **WHEN** `edit_file` is called with `{"path": "main", "edits": [{"old_text": "a", "new_text": "b"}]}`
- **THEN** the first exact occurrence is replaced and the response reports 1 replacement

#### Scenario: Multiple replacements in one call
- **WHEN** `edit_file` is called with `edits` containing 3 non-overlapping pairs
- **THEN** all 3 replacements are applied in a single call and the response reports 3 replacements
- **NOTE** the `replacements` count is the total number of applied hit positions (a `replace_all` pair contributing N hits counts N), not the number of pairs (third-round finding F12)

#### Scenario: Any failed match aborts all
- **WHEN** one pair's `old_text` is not found in the file while other pairs would match
- **THEN** the entire request SHALL return `{"ok":false}` with an error identifying the failing pair, and NO edit is applied (zero modifications)

#### Scenario: Non-unique match without replace_all rejected
- **WHEN** a pair's `old_text` matches multiple locations and its `replace_all` is false
- **THEN** the request SHALL fail with match-location details, and no edits are applied

#### Scenario: Overlapping edits rejected
- **WHEN** two pairs' match ranges overlap in the original content
- **THEN** the request SHALL fail with an "edits overlap" error and no edits are applied

#### Scenario: Per-pair replace_all
- **WHEN** one pair has `replace_all:true` and another does not
- **THEN** only the `replace_all` pair replaces all its occurrences; the other replaces only its first occurrence

#### Scenario: Empty edits array rejected
- **WHEN** `edits` is empty or missing
- **THEN** the response SHALL be `{"ok":false, "error":"edits must contain at least one replacement"}`

#### Scenario: Large edit batch
- **WHEN** more than 100 valid non-overlapping pairs match
- **THEN** the tool SHALL apply the batch atomically

#### Scenario: Empty old_text rejected
- **WHEN** any pair's `old_text` is an empty string
- **THEN** the response SHALL be `{"ok":false, "error":"old_text must not be empty"}` and no edits are applied (prevents an infinite replace loop)

#### Scenario: Existing protections retained
- **WHEN** the target file is binary (NUL in first 512 bytes)
- **THEN** the request SHALL fail with the binary-file error and no edits are applied

### Requirement: Non-text file protection
The system SHALL reject `edit_file` operations on files that appear to be non-text (NUL bytes in the first 512 bytes).

#### Scenario: Non-text file edit rejected
- **WHEN** `edit_file` is called on a file containing NUL bytes within the first 512 bytes
- **THEN** the response SHALL be `{"ok":false, "error":"Cannot edit binary or non-text file"}`. UTF-16 text files (NUL at every other byte) SHALL be rejected.

#### Scenario: Large file edit
- **WHEN** a valid edit targets an observed text file larger than 1MB
- **THEN** the edit SHALL succeed without a fixed file size gate

### Requirement: edit_file requires a prior observation of the file

The `edit_file` tool SHALL refuse to edit a file that this process has not observed. A file counts as observed after a successful `read_file`, a successful `write_file`, or a successful `edit_file` on the same resolved absolute path. The refusal SHALL be reported with `{"ok":false, "code":"not_observed"}` and SHALL include an instruction to read the file first. No file content SHALL be modified when this refusal occurs.

Observation is per path, not per line range: a `read_file` that returned only the first 2000 lines of a longer file, or only an empty body because `offset` lay past the end, still counts as observing the whole file. This boundary SHALL be documented for users rather than silently implied.

#### Scenario: Editing a never-read file is refused

- **WHEN** `edit_file` is called on a path that no earlier tool call in this process has read or written
- **THEN** the response SHALL be `{"ok":false, "code":"not_observed"}` whose error text tells the caller to read the file first, and the file on disk SHALL be unchanged

#### Scenario: A file read earlier in the same process may be edited

- **WHEN** `read_file` succeeded on `a.txt` and `edit_file` is then called on `a.txt` with `old_text` present in that content
- **THEN** the edit SHALL be applied and the response SHALL be `{"ok":true, ...}`

#### Scenario: A file created by write_file may be edited immediately

- **WHEN** `write_file` created `new.txt` and `edit_file` is then called on `new.txt`
- **THEN** the edit SHALL be applied without requiring an intervening `read_file`

#### Scenario: The same file through a different spelling counts as observed

- **WHEN** `read_file` succeeded on `dir/a.txt` and `edit_file` is called on `dir/../dir/a.txt`
- **THEN** the observation SHALL apply (comparison uses the resolved absolute path) and the edit SHALL proceed

#### Scenario: Unreadable targets keep their existing error rather than reporting not_observed

- **WHEN** `edit_file` is called on a directory, or on a file whose first 512 bytes contain a NUL byte, and that target was never observed
- **THEN** the response SHALL be the existing error for that condition (`Path is a directory, not a file: …`, or `Cannot edit binary or non-text file`) and SHALL NOT be `not_observed`

#### Scenario: Reading an empty file counts as an observation

- **WHEN** `read_file` returns `ok:true` for an empty file and `edit_file` is then called on that path
- **THEN** the response SHALL NOT be `not_observed` (whatever the match outcome)

### Requirement: edit_file reports the applied hunks

A successful `edit_file` response SHALL include a `hunks` array describing what was actually replaced. Each element SHALL be `{start_line, old_text, new_text}` where `start_line` is the 1-based line number of the replacement's start in the original file, `old_text` is the exact byte sequence removed from disk, and `new_text` is the text written in its place. There SHALL be one element per applied hit position (a `replace_all` pair contributing N hits produces N elements), ordered by ascending start offset. When whitespace-normalized matching produced the hit, `old_text` SHALL be the bytes actually replaced, not the caller's original `old_text`. The existing `replacements` count and optional `matched_with` field SHALL be unchanged. When the serialized `hunks` would exceed **1MB**, the response SHALL omit `hunks` and instead carry `"hunks_omitted": "too large"` together with the unchanged `replacements` count — the omission SHALL be stated, never silent.

#### Scenario: Line numbers and exact replaced bytes

- **WHEN** `edit_file` replaces `bar` with `BAR` on the third line of a file
- **THEN** the response SHALL contain `hunks` with exactly one element whose `start_line` is `3`, `old_text` is `bar`, and `new_text` is `BAR`, and the file SHALL contain `BAR` at that position

#### Scenario: One element per applied hit

- **WHEN** one pair uses `replace_all:true` and matches 3 occurrences at lines 2, 7 and 9
- **THEN** `hunks` SHALL contain 3 elements ordered by line (2, 7, 9) and `replacements` SHALL be 3

#### Scenario: Normalized match reports the bytes actually replaced

- **WHEN** the file contains a Tab where `old_text` used spaces and the hit is found through whitespace normalization
- **THEN** that hunk's `old_text` SHALL contain the Tab as it exists on disk, and `matched_with` SHALL still be reported

#### Scenario: Multi-line replacement reports its starting line

- **WHEN** a pair replaces three consecutive lines starting at line 10
- **THEN** that hunk's `start_line` SHALL be `10` and `old_text` SHALL contain the three removed lines joined by `\n`

#### Scenario: Failure responses carry no hunks

- **WHEN** any `edit_file` validation fails (empty array, empty `old_text`, overlap, ambiguous match, I/O error)
- **THEN** the response SHALL be `{"ok":false, ...}` with no `hunks` key and the file SHALL be unchanged

#### Scenario: Oversized hunks are omitted with a stated reason

- **WHEN** a successful edit produces hunks whose serialized form would exceed 1MB (for example a single-character `replace_all` over a large file)
- **THEN** the response SHALL carry `{"ok":true, "replacements": N, "hunks_omitted":"too large"}` with no `hunks` key, and the file SHALL contain the fully applied edit

### Requirement: read_file with line numbers and partial reading
The `read_file` tool SHALL return file content with 1-indexed line number prefixes (cat -n format). It SHALL support optional `offset` (start line) and `limit` (line count) parameters for partial reading. Files exceeding 2000 lines SHALL be truncated with a notice when read without offset/limit. Invalid offset values SHALL return an error. An optional positive `column` SHALL start the first selected line at a one-based Unicode scalar position. Additional lines start at column one. File size alone SHALL NOT reject a readable page. When rendering a shortened page the caller SHALL see where to resume from the end of the visible prefix.

#### Scenario: Long first line
- **WHEN** a file larger than 10 MiB has a first line too long to show in a model preview
- **THEN** the model can resume at the next undisplayed character using offset and column, without skipping the middle of that line

#### Scenario: Full file read with line numbers
- **WHEN** `read_file` is called with only a path
- **THEN** the response content SHALL have each line prefixed with its 1-indexed line number, up to 2000 lines

#### Scenario: Partial read with offset and limit
- **WHEN** `read_file` is called with `{"path": "main", "offset": 100, "limit": 50}`
- **THEN** the response SHALL contain lines 100-149 with their original line numbers

#### Scenario: Large file truncation
- **WHEN** `read_file` is called on a file with more than 2000 lines without offset/limit
- **THEN** the response SHALL contain the first 2000 lines and a notice indicating the total line count and how to read more

#### Scenario: Invalid offset rejected
- **WHEN** `read_file` is called with offset <= 0
- **THEN** the response SHALL return `{"ok":false, "error":"offset must be >= 1"}`

#### Scenario: Offset exceeds file length
- **WHEN** `read_file` is called with offset greater than total file lines
- **THEN** the response SHALL return `"offset exceeds file length (N lines)"` with empty content

### Requirement: Diagnostic error on match failure
When both exact and normalized matching fail, the system SHALL return diagnostic information to help the AI correct its `old_text`.

#### Scenario: Closest match provided
- **WHEN** `old_text` does not match the file even after normalization and the closest candidate can be verified within the diagnostic budget
- **THEN** the response SHALL include the closest matching text (by edit distance), its line number, and a list of specific differences (indentation, missing characters, line endings)

#### Scenario: File metadata provided
- **WHEN** an edit fails
- **THEN** the response SHALL include the file's detected indentation style and line ending format

#### Scenario: Expensive similarity hint
- **WHEN** the nearest line cannot be established within the diagnostic work or preview budget
- **THEN** the tool SHALL report `diagnosis.closest_match_omitted`, identify the failed pair and retain indentation and line ending details. It SHALL leave the original file unchanged and permit cancellation.
