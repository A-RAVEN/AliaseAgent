## Why

Turning AliasAgent into a daily coding and code-review productivity tool exposes four high-frequency friction points already confirmed in `Docs/known-bugs.md` and live runs:
1. `sidecar/src/command_jobs.cpp::Stream::shape` still emits 0-byte `spill` references on clean completed commands, and `sidecar/src/subprocess.cpp` drops the OS `GetLastError()` / reason when process spawn fails (`started = false`).
2. `sidecar/src/spill.cpp::read_request` rejects mid-UTF-8 offsets without returning `next_offset` on success or `nearest_valid_offset` on boundary mismatch, forcing agents to guess byte offsets when reading long build/test logs.
3. `sidecar/src/tools.cpp` batch `edit_file` overlap rejection (`"edits overlap"`) omits the colliding edit pair indices.
4. `web/src/components/ChatMarkdown.tsx` lacks GFM table support, and non-user group messages render through `PublicImageMessage` (`web/src/components/GeneratedImage.tsx`) without `preserveLineBreaks`, causing code-review tables and multi-line summaries in group chat to collapse into `|`-separated inline text (`Docs/known-bugs.md`).

## What Changes

- **Command execution diagnostics (`sidecar/src/command_jobs.cpp`, `sidecar/src/subprocess.h`, `sidecar/src/subprocess.cpp`)**:
  - Omit `spill[tag]` when a completed stream has `size == 0` (preserving `spill` whenever `size > 0` or while a background job is still running).
  - Keep `r["error"]` a concise Chinese explanation (preserving the existing `command-tool` contract) and attach structured `os_error` (non-zero OS error code) and `os_error_message` (OS diagnostic text) when process creation fails (`started == false`).
- **UTF-8 safe `read_spill` continuation (`sidecar/src/spill.cpp`)**:
  - Include `next_offset` (`u_offset + u_limit` when `< total`, `null` at EOF) on successful `read_spill` responses.
  - On mid-UTF-8 `offset` or `offset + limit` rejection, return `nearest_valid_offset` alongside the error message without silently altering requested bytes.
- **Batch `edit_file` overlap attribution (`sidecar/src/tools.cpp`)**:
  - Include `pairs: [firstPairIndex, secondPairIndex]` (0-indexed input edit indices) when batch `edit_file` rejects overlapping edits.
- **Group chat GFM Markdown tables & line breaks (`web/package.json`, `web/src/components/ChatMarkdown.tsx`, `web/src/components/GeneratedImage.tsx`, `web/src/group/GroupView.tsx`, `web/src/index.css`, `web/src/group/GroupView.css`)**:
  - Enable GFM table parsing using table-only extensions (`micromark-extension-gfm-table` + `mdast-util-gfm-table`, explicitly WITHOUT GFM autolink-literals so Chinese punctuation adjacent to bare URLs in `detectBareReferences` and `ChatReferences.test.tsx` remain 100% intact).
  - Add optional `preserveLineBreaks?: boolean` (default `false`) to `PublicImageMessage` (`web/src/components/GeneratedImage.tsx`) and pass `preserveLineBreaks` for group chat public replies in `GroupView.tsx`.
- **Documentation & tests**:
  - Update `Docs/user-guide/tools-command.md`, `Docs/user-guide/tools-file.md`, `Docs/user-guide/group-chat.md`, and `Docs/known-bugs.md` entries with verified fix evidence.

## Capabilities

### Modified Capabilities
- `command-tool`: Omit 0-byte spill references on completed empty command streams and expose structured `os_error` / `os_error_message` diagnostics on spawn failure while keeping `error` readable Chinese.
- `tool-output-spill`: Return `next_offset` on `read_spill` success and `nearest_valid_offset` when a requested byte boundary splits a multi-byte UTF-8 character.
- `file-edit-tools`: Report colliding 0-indexed edit pair indices on batch `edit_file` overlap rejection.
- `web-chat-screen`: Render GFM Markdown tables (without breaking Chinese-punctuation bare URL detection) and preserve single line breaks in group chat public messages via `PublicImageMessage` and `ChatMarkdown`.
- `user-documentation`: Sync `tools-command.md`, `tools-file.md`, and `group-chat.md` with the updated tool result fields and Markdown rendering behavior.

## Impact

- Affected code: `sidecar/src/{subprocess.h,subprocess.cpp,command_jobs.cpp,spill.cpp,tools.cpp}`, `sidecar/test/`, `web/{package.json,package-lock.json}`, `web/src/components/{ChatMarkdown.tsx,GeneratedImage.tsx}`, `web/src/group/{GroupView.tsx,GroupView.css}`, `web/src/index.css`, Vitest tests, `Docs/user-guide/`, `Docs/known-bugs.md`.
- Zero new approval dialogs, zero private snapshot engines, zero compaction threshold changes (`TODO.md` locked compaction rules untouched).
