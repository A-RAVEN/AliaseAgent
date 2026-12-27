## 1. Proposal & Pre-Review

- [x] 1.1 Independent read-only pre-review of `proposal.md`, `design.md`, 5 delta specs, and `tasks.md` against `sidecar/src/{subprocess.cpp,command_jobs.cpp,spill.cpp,tools.cpp}`, `web/src/components/{ChatMarkdown.tsx,GeneratedImage.tsx}`, `web/src/group/GroupView.tsx`, and main specs; resolve all blocking findings before implementation.

## 2. C++ Sidecar Coding Tool Hardening (`sidecar/`)

- [ ] 2.1 Add `launch_error_code` and `launch_error_message` to `subprocess::Result` (`sidecar/src/subprocess.h`, `sidecar/src/subprocess.cpp`), capturing `GetLastError()` immediately before cleanup APIs (`DeleteProcThreadAttributeList`) + `FormatMessageW` (Windows) / `errno` (POSIX) across spawn failure branches (`CreatePipe`, invalid UTF-8 `cwd`/`argv`, `CreateProcessW`, `AssignProcessToJobObject`, `ResumeThread`), and expose structured `os_error` + `os_error_message` in `sidecar/src/command_jobs.cpp::Job::snapshot` while keeping `error` readable Chinese.
- [ ] 2.2 Update `sidecar/src/command_jobs.cpp::Stream::shape` to omit `spill[tag]` when `done && size == 0` while preserving `spill` for non-empty or running streams.
- [ ] 2.3 Update `sidecar/src/spill.cpp::read_request` (keeping `FILE* f` open or reading up to 3 lookbehind bytes before closing) to return `next_offset` (`null` at EOF) on success and `nearest_valid_offset` on mid-UTF-8 `offset` or `offset + limit` rejection.
- [ ] 2.4 Update `sidecar/src/tools.cpp` batch `edit_file` overlap rejection to include colliding 0-indexed `pairs: [firstPair, secondPair]`.
- [ ] 2.5 Add Catch2 tests in `sidecar/test/` covering: (a) empty completed `stderr` omitting `spill.stderr` + non-empty `stdout` keeping `spill.stdout`, (b) spawn failure reporting Chinese `error` + non-zero `os_error` + `os_error_message`, (c) multi-byte UTF-8 `read_spill` `next_offset` and `nearest_valid_offset` recovery, and (d) batch `edit_file` overlap returning exact `pairs`. Build sidecar and run `sidecar_tests.exe "~[live]"`.

## 3. Web Group Chat Markdown Tables & Line Breaks (`web/`)

- [ ] 3.1 Add `micromark-extension-gfm-table` and `mdast-util-gfm-table` to `web/package.json` (explicitly NOT full `remark-gfm`, avoiding GFM autolink-literal regressions on Chinese punctuation), wire a table-only remark plugin into `web/src/components/ChatMarkdown.tsx` (preserving memoized `remarkPlugins` stability and `detectBareReferences` inside table cells), add horizontally scrollable table styling in `web/src/index.css` / `web/src/group/GroupView.css` using existing design tokens, add optional `preserveLineBreaks?: boolean` (default `false`) to `PublicImageMessage` in `web/src/components/GeneratedImage.tsx`, and pass `preserveLineBreaks` on group chat public replies in `web/src/group/GroupView.tsx`.
- [ ] 3.2 Add Vitest tests in `web/src/components/ChatReferences.test.tsx` and `web/src/group/GroupView.test.tsx` verifying GFM table rendering (`<table>`/`<thead>`/`<tbody>`), clickable file references inside table cells, preserved Chinese-punctuation bare URL parsing, and preserved single line breaks via `PublicImageMessage`. Run `npm --prefix web run build && npm --prefix web test`.

## 4. Docs, Real Dev Acceptance & Archive

- [ ] 4.1 Update `Docs/user-guide/tools-command.md`, `Docs/user-guide/tools-file.md`, `Docs/user-guide/group-chat.md`, and mark resolved items in `Docs/known-bugs.md` (with verifiable grep check confirming documented field names match implementation).
- [ ] 4.2 Rebuild sidecar DLL (`scripts/rebuild_sidecar.ps1`), Web, and unique dev shell (`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`) in-place; verify in `%USERPROFILE%\.aliasagent-dev` via CLI + real model group message containing a Markdown table, multi-line text, and a clean `run_command` call; verify CLI readback and non-interactive read-only GUI screenshot (`ALERTS=0`, zero dev chats deleted, graceful `core.shutdown --empty`).
- [ ] 4.3 Independent read-only post-review of diffs, Catch2/Vitest outputs, and real dev GUI/CLI evidence; run `python scripts/sync_regression_cases.py`, `--check`, `openspec validate --strict`, and `python scripts/check_native_sources.py`, then archive cleanly.
