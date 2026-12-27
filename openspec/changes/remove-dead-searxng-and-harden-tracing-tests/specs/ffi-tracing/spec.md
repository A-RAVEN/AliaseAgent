## MODIFIED Requirements

### Requirement: Ring buffer dump on crash
On crash, the crash handler SHALL dump the ring buffer of the most recently registered live gateway to the crash log. Registration and lookup SHALL be guarded by one mutex; a destroyed gateway SHALL clear the pointer if it still points at that gateway, so the dump never dereferences freed memory. The automated C++ test suite SHALL verify ring buffer wraparound after more than 256 callbacks (e.g., 300+ SSE events) and assert the dumped crash log header, entry count (capped at 256), chronological retention of newest entries, and empty dump after gateway destruction.

#### Scenario: Crash after FFI calls
- **WHEN** a crash occurs after several FFI callback invocations
- **THEN** the crash log contains "Last N FFI calls:" followed by the most recently registered context's ring buffer contents with timestamps

#### Scenario: Crash after more than 256 FFI calls wraps cleanly
- **WHEN** more than 256 callbacks (e.g., 300 SSE text deltas plus DONE) are dispatched through `ModelGateway` and `dump_ffi_ring_buffer()` runs
- **THEN** the crash log contains "Last 256 FFI calls:" with exactly 256 entries preserving the newest callbacks in order and overwriting the oldest entries

#### Scenario: Crash before any FFI calls
- **WHEN** a crash occurs before any FFI callbacks were invoked
- **THEN** the crash log contains "FFI ring buffer: empty"

#### Scenario: Last gateway destroyed before crash
- **WHEN** the only contexts have been disposed and then a crash occurs
- **THEN** the crash log contains "FFI ring buffer: empty" and does not read the disposed gateway's memory
