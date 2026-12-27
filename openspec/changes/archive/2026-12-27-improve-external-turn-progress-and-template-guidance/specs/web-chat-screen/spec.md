## ADDED Requirements

### Requirement: External runtime turns expose live setup phases before first output
When an external runtime turn (Codex or Antigravity) is starting its process, opening/resuming its external session, or awaiting the initial model response, the core SHALL emit non-persisted live `external.phase` events carrying a human-readable phase label via `Turn::event`, and the web frontend SHALL route and display that label in both single-chat streaming indicators and per-member group streaming status until the first output chunk (including `displayPart` payloads), thinking event, tool activity, finalized message, `turn.failed`, or `agent.streaming=false` arrives, at which point the phase label SHALL clear automatically without cross-member leakage and without being persisted into chat history.

#### Scenario: Live phase updates appear before first output and clear even on displayPart chunks
- **WHEN** the web chat view receives `agent.streaming=true`, `external.phase` with label `"正在启动外部执行器…"`, followed by `external.phase` with `"正在建立外部会话…"` and then `assistant.chunk` (with or without `displayPart`)
- **THEN** the streaming indicator displays `"正在启动外部执行器…"` then `"正在建立外部会话…"`, clears the phase once output arrives, and falls back to `"正在生成…"` when no `external.phase` is active

#### Scenario: Group chat scopes external phase labels per member without cross-talk
- **WHEN** a group session receives `external.phase` for member A while member B is also active or idle, and later receives output or completion for member A
- **THEN** the phase label is associated only with member A and cleared for member A upon output, failure, or stream end without affecting member B

#### Scenario: External phase events are never persisted into chat messages
- **WHEN** an external turn emits `external.phase` events and completes or fails
- **THEN** no `external.phase` text is stored in the `messages` table or shown in reloaded conversation history
