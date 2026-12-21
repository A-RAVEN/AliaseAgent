## MODIFIED Requirements

### Requirement: Context fidelity boundary
The real context view SHALL scope itself to the main-conversation request: it SHALL display the `systemPrompt`, `messages`, and `toolsJson` of that request and SHALL NOT display the seam-selector or summarizer requests that also call the gateway during a folding turn. For a `tool_result`, the view SHALL show exactly what was transmitted on that request. It MUST distinguish the full result, an excerpt and a continuation reference using actual request data. It MUST NOT reconstruct a fuller body from local history and present it as model input.

#### Scenario: Excludes internal folding requests
- **WHEN** a folding turn also fires seam-selector and summarizer gateway calls
- **THEN** the context view shows only the main-conversation request's context, and does not surface those internal calls

#### Scenario: Shows the raw live-sent tool_result body
- **WHEN** the main request includes a complete tool result longer than 8000 UTF-16 units
- **THEN** the view displays the body exactly as sent without inserting a synthetic omission

#### Scenario: Shows an elided replay body honestly
- **WHEN** a replay contains a legacy elision marker, or a live or replayed request carries only a page and a continuation reference
- **THEN** the view preserves the actual transmitted form, including the marker or reference, and identifies the partial body without exposing omitted text
