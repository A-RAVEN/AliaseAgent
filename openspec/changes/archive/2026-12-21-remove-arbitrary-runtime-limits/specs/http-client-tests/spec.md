## MODIFIED Requirements

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

### Requirement: HTTP request construction
The C++ Sidecar SHALL construct HTTP POST requests with correct headers and JSON body.

#### Scenario: Request includes required headers
- **WHEN** build_request constructs an HTTP request
- **THEN** the request includes headers: x-api-key, anthropic-version: 2023-06-01, content-type: application/json

#### Scenario: Request body includes all fields
- **WHEN** build_request constructs an HTTP request with all fields present
- **THEN** the JSON body includes model, messages, system, tools, stream:true, and the supplied max_tokens when specified

#### Scenario: Optional fields omitted when empty
- **WHEN** system is empty/null or tools is empty/null
- **THEN** the corresponding field is excluded from the JSON body

#### Scenario: Default base_url
- **WHEN** base_url is empty or null
- **THEN** the URL defaults to `https://api.anthropic.com/v1/messages`
