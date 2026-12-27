# Design: Harden Coding Tools and Group Markdown Rendering (Stage F1)

## 1. Command Output & Subprocess Launch Diagnostics (`sidecar/src/`)

- **`subprocess::Result` (`sidecar/src/subprocess.h`, `sidecar/src/subprocess.cpp`)**:
  - Add `unsigned long launch_error_code = 0;` and `std::string launch_error_message;` to `subprocess::Result`.
  - On Windows (`start_process_wide`), capture `GetLastError()` **immediately** after `CreateProcessW` (or early `CreatePipe` / `AssignProcessToJobObject` / `ResumeThread` failure) **before** calling `DeleteProcThreadAttributeList` or any cleanup Win32 API that could overwrite last-error, and format it via `FormatMessageW` (converted with `wide_to_utf8`). Also populate `launch_error_message` on invalid UTF-8 `cwd`/`argv` failure.
  - On POSIX, capture `errno` / `strerror` on spawn failure.
- **`command_jobs.cpp::Job` & `Stream::shape`**:
  - Store `launch_error_code` and `launch_error_message` on `Job` from `subprocess::Result`.
  - When `launch_failed` (`done && !started && !killed`), keep `r["error"]` as the concise Chinese human-readable explanation (preserving `openspec/specs/command-tool/spec.md`'s requirement that `error` is Chinese prose without English stack traces or raw internal codes), and attach structured diagnostic fields `r["os_error"] = launch_error_code` (when non-zero) and `r["os_error_message"] = launch_error_message` (when non-empty).
  - In `Stream::shape(json& row, const char* tag, size_t preview, bool consume, bool done)`:
    - Emit `row["spill"][tag]` ONLY when `file.ok && (size > 0 || !done)`. Completed empty streams (`done && size == 0`) omit `spill[tag]` while preserving `row[tag] = ""` and `row["truncated"][tag] = false`.

## 2. UTF-8 Continuation Hints in `read_spill` (`sidecar/src/spill.cpp`)

- In `spill::read_request`:
  - Keep `FILE* f` open (or read up to 3 lookbehind bytes before `u_offset` before closing `f`) so boundary checks can inspect the split code point's leading byte without reopening the file.
  - **On success**: add `"next_offset"` to the returned JSON: `u_offset + u_limit < u_total ? json(static_cast<long long>(u_offset + u_limit)) : json(nullptr)`. Preserve all existing keys (`ok`, `text`, `bytes_read`, `total_bytes`).
  - **On mid-UTF-8 `offset` rejection** (`u_offset > 0 && !is_char_start(slice, 0)`): scan backward up to 3 bytes (RFC 3629 max UTF-8 continuation bytes, platform standard) within `[0, u_offset]` to find the start of the split character and return `{"ok": false, "error": "...", "nearest_valid_offset": N}`.
  - **On mid-UTF-8 `offset + limit` rejection**: scan backward up to 3 bytes from `u_offset + u_limit` within `(u_offset, u_total]` to find the preceding valid UTF-8 character boundary and return `{"ok": false, "error": "...", "nearest_valid_offset": M}` (so caller can pass `limit = M - offset`).
  - Never silently alter requested bytes — keep fail-closed semantics with deterministic recovery coordinates.

## 3. Batch `edit_file` Overlap Pair Attribution (`sidecar/src/tools.cpp`)

- In `tools.cpp` batch `edit_file` overlap detection (`if (hits[i].start < hits[i - 1].end)`):
  - Add `resp["pairs"] = json::array({hits[i - 1].pair, hits[i].pair});` alongside `ok: false` and `error: "edits overlap"`, matching the existing 0-indexed `pair` convention returned by `old_text not found` and `old_text matches N locations`.

## 4. Group Chat GFM Markdown Tables & Line Breaks (`web/src/`)

- **Table-only GFM extension without autolink-literals (`web/package.json`, `web/src/components/ChatMarkdown.tsx`)**:
  - Do **NOT** use full `remark-gfm`, because `remark-gfm` unconditionally enables GFM autolink-literals, which swallow adjacent Chinese punctuation (`。`, `，`, `）`, `】`) before `detectBareReferences` runs and breaks `web/src/components/ChatReferences.test.tsx`.
  - Instead, register a lightweight remark plugin in `ChatMarkdown.tsx` attaching ONLY `micromark-extension-gfm-table` (`gfmTable`) and `mdast-util-gfm-table` (`gfmTableFromMarkdown`) onto the processor's `micromarkExtensions` / `fromMarkdownExtensions` (preserving `useMemo` stability from Stage C2 and keeping `detectBareReferences` sole owner of bare URLs and file paths, including inside `tableCell` nodes).
  - Wrap `<table>` via `ChatMarkdown`'s `mergedComponents` in `<div className="markdown-table-wrap"><table>...</table></div>` styled with existing CSS design tokens in `web/src/index.css` and `web/src/group/GroupView.css`.
- **Group public reply line breaks (`web/src/components/GeneratedImage.tsx`, `web/src/group/GroupView.tsx`)**:
  - Add optional `preserveLineBreaks?: boolean` (default `false`, preserving single-chat `MessageList.tsx` behavior) to `PublicImageMessage` in `web/src/components/GeneratedImage.tsx` and forward it to `<ChatMarkdown>`.
  - Pass `preserveLineBreaks` from `GroupView.tsx` on group public message `<PublicImageMessage>` renders (user messages in `GroupView.tsx` already pass `preserveLineBreaks`).

## 5. Verification Plan

- **C++ Catch2 (`sidecar/test/`)**:
  - Clean `echo` with empty `stderr` omits `spill.stderr` (0-byte), non-empty `stdout` retains `spill.stdout`, and spawn failure populates Chinese `error` + non-zero `os_error` + `os_error_message`.
  - Multi-byte Chinese UTF-8 `read_spill` returns `next_offset` on partial read, `null` at EOF, and `nearest_valid_offset` on mid-character `offset` and `offset + limit`.
  - Overlapping batch `edit_file` returns `ok: false`, `error: "edits overlap"`, and exact `pairs: [a, b]`.
- **Web Vitest (`web/src/components/ChatReferences.test.tsx`, `web/src/group/GroupView.test.tsx`)**:
  - Existing `ChatReferences.test.tsx` (including Chinese-punctuation bare URL test) passes unchanged.
  - New tests render a GFM pipe table with clickable file references and multi-line group public replies via `PublicImageMessage`, asserting `<table>`/`<thead>`/`<tbody>`/`<tr>`/`<td>`/`<br>` and clickable reference chips.
- **Real Dev GUI & CLI Acceptance**:
  - Rebuild sidecar DLL + Web + unique dev shell (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`) in-place; verify a real dev group reply containing a Markdown table, multi-line text, and clean `run_command` via CLI readback and non-interactive read-only GUI screenshot (`ALERTS=0`, zero dev chats deleted).
