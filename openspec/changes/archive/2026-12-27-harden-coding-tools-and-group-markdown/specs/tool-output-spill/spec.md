## ADDED Requirements

### Requirement: `read_spill` provides deterministic UTF-8 continuation offsets
Successful `read_spill` responses SHALL include `next_offset` (`offset + bytes_read` when unread bytes remain, or `null` at EOF). When a requested `offset` or `offset + limit` splits a multi-byte UTF-8 character, `read_spill` SHALL continue to fail closed (`ok: false`) and SHALL include `nearest_valid_offset` pointing to an adjacent valid UTF-8 code-point boundary.

#### Scenario: Sequential `read_spill` returns `next_offset` until EOF
- **WHEN** a caller reads a multi-chunk UTF-8 spill file via `read_spill(ref, offset, limit)`
- **THEN** partial reads return `ok: true` with `next_offset = offset + bytes_read`, and the final read reaching `total_bytes` returns `next_offset: null`

#### Scenario: Mid-character UTF-8 cut returns `nearest_valid_offset`
- **WHEN** `read_spill` is invoked with an `offset` or `offset + limit` landing inside a multi-byte UTF-8 sequence (e.g. a 3-byte Chinese character)
- **THEN** `read_spill` returns `ok: false` with a descriptive error and integer `nearest_valid_offset` at a valid UTF-8 character boundary so the next call succeeds without guessing
