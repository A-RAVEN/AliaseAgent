## MODIFIED Requirements

### Requirement: Send message via FFI
The system SHALL provide a C function `send_message` whose first parameter is the context handle, followed by api key, base URL, model, system prompt, messages JSON, tools JSON, thinking mode (string), thinking effort (string), four callback function pointers (on_chunk, on_tool_call, on_thinking, on_done), and finally `int request_id`. The function SHALL return a request ID integer. An unknown or disposed handle SHALL return a negative code and deliver an `unknown_context` error through `on_done` without starting HTTP. The existing empty-or-null-api-key early return SHALL remain `return 1` with `on_done(0, "", "", 0, 0)` and no HTTP request; it is not the invalid-parameter error path.

#### Scenario: Successful invocation
- **WHEN** 旧核心 calls `send_message` with a valid context handle, valid parameters and callbacks
- **THEN** C++ side begins processing on that context's model gateway and returns a non-negative request ID

#### Scenario: Thinking mode and effort passed
- **WHEN** 旧核心 calls `send_message` with `thinking_mode = "adaptive"` and `thinking_effort = "high"`
- **THEN** the C++ side receives both values and includes adaptive thinking configuration in the API request

#### Scenario: Thinking disabled
- **WHEN** 旧核心 calls `send_message` with `thinking_mode = "disabled"` or empty string
- **THEN** the C++ side explicitly disables thinking and leaves the output length to the provider

#### Scenario: Invalid parameters
- **WHEN** 旧核心 calls `send_message` with an invalid context-independent parameter (for example malformed messages JSON)
- **THEN** C++ side returns a negative error code and calls on_done with the corresponding error

#### Scenario: Empty api key keeps the existing early return
- **WHEN** 旧核心 calls `send_message` with an empty or null api key on a valid context
- **THEN** C++ side returns 1, calls on_done(0, "", "", 0, 0), and starts no HTTP request

#### Scenario: Unknown context
- **WHEN** 旧核心 calls `send_message` with an unknown context handle
- **THEN** C++ returns a negative code, delivers `unknown_context` through on_done, and does not enqueue the request

#### Scenario: Versioned gateway budget
- **WHEN** the Rust host calls `send_message_with_userdata_v2` with the resolved output budget
- **THEN** the transport SHALL send a positive budget as `max_tokens`, omit it for zero, and preserve the original ABI for callers of the legacy export
