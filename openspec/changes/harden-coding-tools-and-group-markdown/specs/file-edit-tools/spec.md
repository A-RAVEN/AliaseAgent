## ADDED Requirements

### Requirement: Batch `edit_file` overlap rejection identifies the colliding edit indices
When a multi-edit `edit_file` batch is rejected because two edit ranges overlap, the error response SHALL identify both colliding 0-indexed edit pair positions in `pairs`.

#### Scenario: Overlapping batch edits report colliding pair indices
- **WHEN** `edit_file` receives a batch of edits where edit index `a` and edit index `b` match overlapping byte ranges in the target file
- **THEN** `edit_file` leaves the file unchanged and returns `ok: false`, `error: "edits overlap"`, and `pairs: [a, b]`
