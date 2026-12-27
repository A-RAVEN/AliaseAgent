## ADDED Requirements

### Requirement: Unbounded spill guidance paths, overflow-safe out-of-range rejection, and streaming range reads
`spill.cpp::shape_stream` SHALL construct the `read_spill` hint dynamically without a 256-byte fixed buffer so long group spill paths are never truncated. `spill.cpp::read_request` SHALL use unsigned/overflow-safe arithmetic for `offset`, `limit`, and `preview_chars * 2`, SHALL strictly return `ok: false` with an out-of-range error whenever `offset > total` or `limit > total - offset` (never silently clamping or returning empty success), and SHALL seek and read only the requested byte slice (plus a 1-byte lookahead when `offset + limit < total` to verify UTF-8 boundary alignment) rather than loading the entire spill file into memory.

#### Scenario: Long group spill path preserves full read_spill hint
- **WHEN** a spill file path exceeds 256 bytes (such as a group-scoped session directory under a long user profile path)
- **THEN** the generated `how` hint contains the complete, untruncated file path and offset parameters.

#### Scenario: Overflowing offset or limit is rejected as out-of-range without UB
- **WHEN** `read_spill` is called with `offset` near `INT64_MAX` and a positive `limit`, or `preview_chars` near `INT64_MAX`
- **THEN** bounds arithmetic uses overflow-safe unsigned checks and returns `ok: false` with an explicit out-of-range error without undefined behavior, silent clamping, or loading the entire file into memory.
