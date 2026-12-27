## ADDED Requirements

### Requirement: Retired one-time legacy maintenance entry removed from sidebar
After the one-time pre-upgrade legacy dev-chat cleanup is retired, the Web sidebar SHALL NOT render the retired `LegacyReview` ("查看升级前的会话范围") entry, and the core RPC surface SHALL NOT expose `context.legacy.preview` or `context.legacy.review` maintenance methods while preserving all normal lossless conversation history views.

#### Scenario: Dev sidebar omits retired legacy review entry while preserving lossless history
- **WHEN** the desktop dev build renders the main sidebar after Stage E retirement
- **THEN** no `LegacyReview` button is shown in the sidebar footer, while member lossless history views remain fully accessible.
