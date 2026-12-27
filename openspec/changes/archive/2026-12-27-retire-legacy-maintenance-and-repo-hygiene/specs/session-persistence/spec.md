## ADDED Requirements

### Requirement: Non-destructive cleanup of completed one-time boundary triggers
When opening an existing SQLite database that contains a completed one-time `legacy_boundary` record (`completed IS NOT NULL`), the store initialization SHALL idempotently drop all leftover `boundary_*` triggers without deleting or altering any sessions, messages, summaries, history records, or non-boundary triggers.

#### Scenario: Completed legacy boundary drops obsolete boundary triggers on open
- **WHEN** `store::open` opens a database containing `legacy_boundary(completed IS NOT NULL)` and leftover `boundary_*` triggers alongside active chat rows and `history_*` triggers
- **THEN** all `boundary_*` triggers are dropped, all `history_*` and operational triggers remain intact, and every session, message, and history row is preserved unchanged.

#### Scenario: Incomplete legacy boundary does not drop boundary triggers prematurely
- **WHEN** a database contains `legacy_boundary(completed IS NULL)`
- **THEN** `store::open` leaves existing triggers untouched.
