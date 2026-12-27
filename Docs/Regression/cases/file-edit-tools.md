# file-edit-tools

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-90fe9b28d172fd3a.66f84455dfb3906e Long first line

**read_file with line numbers and partial reading** · 主规格

- **WHEN** a file larger than 10 MiB has a first line too long to show in a model preview
- **THEN** the model can resume at the next undisplayed character using offset and column, without skipping the middle of that line

### S-31f6c7ad5b29b385.b4d6684f111a51f8 Full file read with line numbers

**read_file with line numbers and partial reading** · 主规格

- **WHEN** `read_file` is called with only a path
- **THEN** the response content SHALL have each line prefixed with its 1-indexed line number, up to 2000 lines

### S-f863d49ddce5fb2a.7b0bec5a2d1461bb Partial read with offset and limit

**read_file with line numbers and partial reading** · 主规格

- **WHEN** `read_file` is called with `{"path": "main", "offset": 100, "limit": 50}`
- **THEN** the response SHALL contain lines 100-149 with their original line numbers

### S-23ac2858ac95a8e2.e2d87af11a0530d7 Large file truncation

**read_file with line numbers and partial reading** · 主规格

- **WHEN** `read_file` is called on a file with more than 2000 lines without offset/limit
- **THEN** the response SHALL contain the first 2000 lines and a notice indicating the total line count and how to read more

### S-8cd402f11185d4de.47de112d49d58f5d Invalid offset rejected

**read_file with line numbers and partial reading** · 主规格

- **WHEN** `read_file` is called with offset <= 0
- **THEN** the response SHALL return `{"ok":false, "error":"offset must be >= 1"}`

### S-8604510fba0d0d62.7e98e46e41050e68 Offset exceeds file length

**read_file with line numbers and partial reading** · 主规格

- **WHEN** `read_file` is called with offset greater than total file lines
- **THEN** the response SHALL return `"offset exceeds file length (N lines)"` with empty content

### S-3dba9568f4de3dcc.2e5f4735a7faf4e6 Create new file

**write_file creates or overwrites files** · 主规格

- **WHEN** `write_file` is called with a path that does not exist and valid content
- **THEN** the file SHALL be created with the given content, parent directories created if needed, and the response SHALL include `{"ok":true, "bytes_written": N, "created": true}`

### S-2f2fb3b29134f4fb.80d36e6085abd910 Overwrite existing file

**write_file creates or overwrites files** · 主规格

- **WHEN** `write_file` is called with a path that already exists
- **THEN** the file content SHALL be completely replaced with the new content, and the response SHALL include `{"ok":true, "created": false}`

### S-a78cc60b7d2fb81c.bf2a20c537b4d3a4 Path outside workspace accepted

**write_file creates or overwrites files** · 主规格

- **WHEN** `write_file` is called with a path that resolves outside the workspace
- **THEN** a writable target SHALL be created or overwritten with the requested content

### S-cd048125a7a40144.8ebf4355370eb9e7 Single replacement

**edit_file with exact string matching** · 主规格

- **WHEN** `edit_file` is called with `{"path": "main", "edits": [{"old_text": "a", "new_text": "b"}]}`
- **THEN** the first exact occurrence is replaced and the response reports 1 replacement

### S-93e5365fc2a73ec1.c17971406d607177 Multiple replacements in one call

**edit_file with exact string matching** · 主规格

- **WHEN** `edit_file` is called with `edits` containing 3 non-overlapping pairs
- **THEN** all 3 replacements are applied in a single call and the response reports 3 replacements
- **NOTE** the `replacements` count is the total number of applied hit positions (a `replace_all` pair contributing N hits counts N), not the number of pairs (third-round finding F12)

### S-cbad834b2427316a.57dcb2c4dba09aa3 Any failed match aborts all

**edit_file with exact string matching** · 主规格

- **WHEN** one pair's `old_text` is not found in the file while other pairs would match
- **THEN** the entire request SHALL return `{"ok":false}` with an error identifying the failing pair, and NO edit is applied (zero modifications)

### S-ec11f0c30ef6e906.343292b48441a303 Non-unique match without replace_all rejected

**edit_file with exact string matching** · 主规格

- **WHEN** a pair's `old_text` matches multiple locations and its `replace_all` is false
- **THEN** the request SHALL fail with match-location details, and no edits are applied

### S-fddc7ceed9d19e36.c1dc277f329f5437 Overlapping edits rejected

**edit_file with exact string matching** · 主规格

- **WHEN** two pairs' match ranges overlap in the original content
- **THEN** the request SHALL fail with an "edits overlap" error and no edits are applied

### S-5b9762fc10856440.ad5bad83d9071184 Per-pair replace_all

**edit_file with exact string matching** · 主规格

- **WHEN** one pair has `replace_all:true` and another does not
- **THEN** only the `replace_all` pair replaces all its occurrences; the other replaces only its first occurrence

### S-6dc651ed87a5fad8.7a40f01d6697f6a9 Empty edits array rejected

**edit_file with exact string matching** · 主规格

- **WHEN** `edits` is empty or missing
- **THEN** the response SHALL be `{"ok":false, "error":"edits must contain at least one replacement"}`

### S-76e236aef82d2ef4.a51e59da6a59bcab Large edit batch

**edit_file with exact string matching** · 主规格

- **WHEN** more than 100 valid non-overlapping pairs match
- **THEN** the tool SHALL apply the batch atomically

### S-eec275129b6af7d0.7d5ed7c8382913cb Empty old_text rejected

**edit_file with exact string matching** · 主规格

- **WHEN** any pair's `old_text` is an empty string
- **THEN** the response SHALL be `{"ok":false, "error":"old_text must not be empty"}` and no edits are applied (prevents an infinite replace loop)

### S-e867e0ceea50ffc3.65ab881f916ac760 Existing protections retained

**edit_file with exact string matching** · 主规格

- **WHEN** the target file is binary (NUL in first 512 bytes)
- **THEN** the request SHALL fail with the binary-file error and no edits are applied

### S-c4239bc88a2751ea.fc68ead5f8af668f Two workspaces edit one file

**edit_file with exact string matching** · 主规格

- **WHEN** two contexts have read the same file outside their workspaces and the first commits a different version
- **THEN** the second edit SHALL be refused as stale until the new version is observed

### S-f815e4b52c00e3d2.3da3f5bd846f184c CRLF vs LF mismatch auto-corrected

**Whitespace-normalized matching** · 主规格

- **WHEN** the file uses CRLF line endings and `old_text` uses LF
- **THEN** the system SHALL match after normalization and perform the edit, returning a note that whitespace normalization was applied

### S-9fd1db52d60f4b68.138125088c8fbd55 Indentation mismatch auto-corrected

**Whitespace-normalized matching** · 主规格

- **WHEN** the file uses detected dominant indentation and `old_text` uses a different indentation style
- **THEN** the system SHALL match after normalization if the match is unique

### S-3b445595917014af.73ffb26fcf2830be Normalized match ambiguous returns line numbers

**Whitespace-normalized matching** · 主规格

- **WHEN** whitespace normalization produces multiple matches
- **THEN** the edit SHALL be rejected with an error listing the matching line numbers (same behavior as Tier 1 multiple match)

### S-bbf87bd4c4f0d023.86034d1dfd702936 Closest match provided

**Diagnostic error on match failure** · 主规格

- **WHEN** `old_text` does not match the file even after normalization and the closest candidate can be verified within the diagnostic budget
- **THEN** the response SHALL include the closest matching text (by edit distance), its line number, and a list of specific differences (indentation, missing characters, line endings)

### S-3ead5b489f443e88.f3d1d83eab9dc66c File metadata provided

**Diagnostic error on match failure** · 主规格

- **WHEN** an edit fails
- **THEN** the response SHALL include the file's detected indentation style and line ending format

### S-d329692fb34c3b34.b72b382a325c6ad0 Expensive similarity hint

**Diagnostic error on match failure** · 主规格

- **WHEN** the nearest line cannot be established within the diagnostic work or preview budget
- **THEN** the tool SHALL report `diagnosis.closest_match_omitted`, identify the failed pair and retain indentation and line ending details. It SHALL leave the original file unchanged and permit cancellation.

### S-b4e8528ff56d1d6c.2d362d796ecc8eef Non-text file edit rejected

**Non-text file protection** · 主规格

- **WHEN** `edit_file` is called on a file containing NUL bytes within the first 512 bytes
- **THEN** the response SHALL be `{"ok":false, "error":"Cannot edit binary or non-text file"}`. UTF-16 text files (NUL at every other byte) SHALL be rejected.

### S-b45d95b53470aa51.bb067fa2b4219407 Large file edit

**Non-text file protection** · 主规格

- **WHEN** a valid edit targets an observed text file larger than 1MB
- **THEN** the edit SHALL succeed without a fixed file size gate

### S-d139652786d30728.6453f58358b0bdea Tools available without search providers

**File edit tools always available** · 主规格

- **WHEN** no search providers are configured and an Agent's resolved configuration includes `write_file` and `edit_file`
- **THEN** `write_file` and `edit_file` SHALL still appear in the tool definitions sent to the AI

### S-50bc5eca79aab3de.ce4c59c9634a723a Tools excluded by an Agent template

**File edit tools always available** · 主规格

- **WHEN** an Agent's resolved configuration excludes `write_file` or `edit_file`
- **THEN** the excluded tool SHALL NOT appear in that Agent's tool definitions, without affecting other Agents that allow it

### S-a9f8fe3e6c125b2e.ce2549ef410dab9a Successful edit leaves no temporary file

**File writes are atomic** · 主规格

- **WHEN** `edit_file` succeeds on `notes.txt`
- **THEN** the file content equals the expected edited content, and the containing directory contains no entry whose name starts with `notes.txt.tmp`

### S-07160716f31af932.db9341ba794a13d9 Failed publication keeps the original content

**File writes are atomic** · 主规格

- **WHEN** the final rename fails (for example the target is read-only)
- **THEN** `edit_file` SHALL return `{"ok":false}` with an error mentioning that the file could not be replaced, the target file's bytes SHALL equal the bytes before the call, and no temporary file SHALL remain

### S-7fbb3628a22263a6.b1254aa05e21f509 write_file uses the same atomic publication

**File writes are atomic** · 主规格

- **WHEN** `write_file` overwrites an existing file
- **THEN** the overwrite SHALL go through the same temporary-file-and-rename path, and the pre-existing content SHALL be recoverable by the operating system's file system guarantees if the write never completes

### S-e1c570802b6ac763.30ba1dbd3b4954c5 Editing a never-read file is refused

**edit_file requires a prior observation of the file** · 主规格

- **WHEN** `edit_file` is called on a path that no earlier tool call in this process has read or written
- **THEN** the response SHALL be `{"ok":false, "code":"not_observed"}` whose error text tells the caller to read the file first, and the file on disk SHALL be unchanged

### S-14fe6314ef040ecc.d1da3a8daed6e182 A file read earlier in the same process may be edited

**edit_file requires a prior observation of the file** · 主规格

- **WHEN** `read_file` succeeded on `a.txt` and `edit_file` is then called on `a.txt` with `old_text` present in that content
- **THEN** the edit SHALL be applied and the response SHALL be `{"ok":true, ...}`

### S-7b4bfa5a81668538.13b7c0eed36be449 A file created by write_file may be edited immediately

**edit_file requires a prior observation of the file** · 主规格

- **WHEN** `write_file` created `new.txt` and `edit_file` is then called on `new.txt`
- **THEN** the edit SHALL be applied without requiring an intervening `read_file`

### S-b121866585c5cc38.b6ee1d7d389b74ab The same file through a different spelling counts as observed

**edit_file requires a prior observation of the file** · 主规格

- **WHEN** `read_file` succeeded on `dir/a.txt` and `edit_file` is called on `dir/../dir/a.txt`
- **THEN** the observation SHALL apply (comparison uses the resolved absolute path) and the edit SHALL proceed

### S-d7d66d6d0180b02f.65f81a42b8a580f5 Unreadable targets keep their existing error rather than reporting not_observed

**edit_file requires a prior observation of the file** · 主规格

- **WHEN** `edit_file` is called on a directory, or on a file whose first 512 bytes contain a NUL byte, and that target was never observed
- **THEN** the response SHALL be the existing error for that condition (`Path is a directory, not a file: …`, or `Cannot edit binary or non-text file`) and SHALL NOT be `not_observed`

### S-5e1e8ef30d56b2f3.1440f9680c21d7c8 Reading an empty file counts as an observation

**edit_file requires a prior observation of the file** · 主规格

- **WHEN** `read_file` returns `ok:true` for an empty file and `edit_file` is then called on that path
- **THEN** the response SHALL NOT be `not_observed` (whatever the match outcome)

### S-5b78a39be9da5de4.2d1c6e984b49860c External modification is detected

**edit_file rejects a stale observation** · 主规格

- **WHEN** `read_file` succeeded on `a.txt`, the file is then modified outside the tools (content and size changed), and `edit_file` is called with `old_text` that still exists in the new content
- **THEN** the response SHALL be `{"ok":false, "code":"stale"}`, the file SHALL be unchanged, and the error text SHALL tell the caller to read the file again

### S-a53a8eb46f3891e9.4e9e4fe4eeccfe72 Staleness wins over a match failure

**edit_file rejects a stale observation** · 主规格

- **WHEN** the file changed after being read and the supplied `old_text` no longer exists in the current content
- **THEN** the response SHALL be `{"ok":false, "code":"stale"}` rather than a "not found" diagnostic, because the caller's content basis is outdated

### S-704654887bfc9c25.8585fb05d374e76f Reading again clears the staleness

**edit_file rejects a stale observation** · 主规格

- **WHEN** a `stale` refusal occurred and `read_file` then succeeds on the same path with no further external change
- **THEN** a following `edit_file` with content from that new read SHALL apply successfully

### S-c6f35c53ef54ff3d.645100f80f245fdc An edit the tool itself performed counts as an observation

**edit_file rejects a stale observation** · 主规格

- **WHEN** `read_file` succeeded on `a.txt`, `edit_file` replaced `aaa` with `bbb`, and a second `edit_file` then replaces `bbb` with `ccc` **without** an intervening `read_file`
- **THEN** the second edit SHALL apply without reporting `stale` or `not_observed` (a successful edit records the new version)

### S-60ca8140c08bf677.d6005b6c23e16a5c A read that only reports an offset past the end still counts

**edit_file rejects a stale observation** · 主规格

- **WHEN** `read_file` returned `ok:true` with the `offset exceeds file length` notice and `edit_file` is then called on that path
- **THEN** the response SHALL NOT be `not_observed`

### S-59b13681d60e5269.80bc17ff80412264 Line numbers and exact replaced bytes

**edit_file reports the applied hunks** · 主规格

- **WHEN** `edit_file` replaces `bar` with `BAR` on the third line of a file
- **THEN** the response SHALL contain `hunks` with exactly one element whose `start_line` is `3`, `old_text` is `bar`, and `new_text` is `BAR`, and the file SHALL contain `BAR` at that position

### S-8ca9ccd2ee5201f2.ba4f977d66b399f4 One element per applied hit

**edit_file reports the applied hunks** · 主规格

- **WHEN** one pair uses `replace_all:true` and matches 3 occurrences at lines 2, 7 and 9
- **THEN** `hunks` SHALL contain 3 elements ordered by line (2, 7, 9) and `replacements` SHALL be 3

### S-02849a4c3461a13c.3c36ae4a95e16bf1 Normalized match reports the bytes actually replaced

**edit_file reports the applied hunks** · 主规格

- **WHEN** the file contains a Tab where `old_text` used spaces and the hit is found through whitespace normalization
- **THEN** that hunk's `old_text` SHALL contain the Tab as it exists on disk, and `matched_with` SHALL still be reported

### S-367f4997df1400f8.63f8d6b69455d298 Multi-line replacement reports its starting line

**edit_file reports the applied hunks** · 主规格

- **WHEN** a pair replaces three consecutive lines starting at line 10
- **THEN** that hunk's `start_line` SHALL be `10` and `old_text` SHALL contain the three removed lines joined by `\n`

### S-ce0cfe3eb828bef8.25c7ffebeb817d86 Failure responses carry no hunks

**edit_file reports the applied hunks** · 主规格

- **WHEN** any `edit_file` validation fails (empty array, empty `old_text`, overlap, ambiguous match, I/O error)
- **THEN** the response SHALL be `{"ok":false, ...}` with no `hunks` key and the file SHALL be unchanged

### S-aff779b124c122a1.06b495cc7e626ed3 Oversized hunks are omitted with a stated reason

**edit_file reports the applied hunks** · 主规格

- **WHEN** a successful edit produces hunks whose serialized form would exceed 1MB (for example a single-character `replace_all` over a large file)
- **THEN** the response SHALL carry `{"ok":true, "replacements": N, "hunks_omitted":"too large"}` with no `hunks` key, and the file SHALL contain the fully applied edit

### S-ceceb629312ab9b0.f50a701fc19fc36d Overlapping batch edits report colliding pair indices

**Batch `edit_file` overlap rejection identifies the colliding edit indices** · harden-coding-tools-and-group-markdown (ADDED)

- **WHEN** `edit_file` receives a batch of edits where edit index `a` and edit index `b` match overlapping byte ranges in the target file
- **THEN** `edit_file` leaves the file unchanged and returns `ok: false`, `error: "edits overlap"`, and `pairs: [a, b]`
