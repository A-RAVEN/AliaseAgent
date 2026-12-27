## ADDED Requirements

### Requirement: Mobile RPC allowlist alignment for public task process and video analysis defaults
`check_mobile` SHALL allow paired mobile clients to call `group.task.get` when `publicOnly` is explicitly `true` (rejecting non-`publicOnly` mobile calls with `-32602` so unredacted receipts remain desktop-only) and SHALL allow `videoAnalysis.setDefault` (matching `videoGeneration.setDefault` and `imageGeneration.setDefault`).

#### Scenario: Mobile client expands public group process row via group.task.get
- **WHEN** a paired mobile client invokes `group.task.get` with `publicOnly: true`
- **THEN** the core accepts the request and returns the public process evidence instead of `-32601 Method not found`
- **AND** when a paired mobile client invokes `group.task.get` without `publicOnly: true`, the core rejects it with `-32602`.

#### Scenario: Mobile client updates default video analysis model
- **WHEN** a paired mobile client invokes `videoAnalysis.setDefault`
- **THEN** the core accepts the request under the same mobile management policy as `videoGeneration.setDefault` and `imageGeneration.setDefault`.
