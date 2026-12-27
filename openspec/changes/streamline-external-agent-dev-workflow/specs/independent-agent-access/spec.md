## ADDED Requirements

### Requirement: Explicit participant receipt queries include read-only public delivery summaries when `can_read` is granted
When an authorized independent caller with `can_read` explicitly invokes `participant receipt`, the response SHALL include a read-only `delivery` summary containing `publicSeqs` (public replies triggered by that request after `historyAfterSeq`) and `works` (`{id, state, title}` for formal works associated with that request), without exposing private member tool bodies or bypassing `can_read` / `historyAfterSeq` restrictions. Idempotent `post`/`delegate` replay responses SHALL remain unchanged, and `participant events` SHALL remain text-free.

#### Scenario: Caller with `can_read` receives structured `delivery` summary on explicit `participant receipt`
- **WHEN** an independent caller with `read`, `send`, and `delegate` grants completes a `delegate` request that produces formal work items and public replies, and queries `participant receipt`
- **THEN** the explicit `participant receipt` response includes `delivery.publicSeqs` and `delivery.works` matching the public records, contains zero private member tool arguments or pre-grant messages, and `participant events` continues to emit text-free event metadata only

#### Scenario: Caller without `can_read` receives base receipt without `delivery`, and replay equality is preserved
- **WHEN** an independent caller without `read` queries `participant receipt`, OR a caller replays an identical `post`/`delegate` request with the same `clientRequestId`
- **THEN** the caller without `read` receives base delegation status without `delivery` or unauthorized history, and identical `post`/`delegate` replays return the exact original receipt without mutable `delivery` drift
