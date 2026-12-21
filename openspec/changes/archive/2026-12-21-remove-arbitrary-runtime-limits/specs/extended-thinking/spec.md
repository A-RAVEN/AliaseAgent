## MODIFIED Requirements

### Requirement: Extended thinking enablement via adaptive API
When an agent type config specifies a valid `thinking_effort` (`"low"`, `"medium"`, `"high"`, `"xhigh"`, or `"max"`), the C++ Sidecar SHALL include `"thinking":{"type":"adaptive","display":"summarized"}` and `"output_config":{"effort":"<level>"}` in the API request body. The output limit SHALL follow the model and remaining input window independently of thinking. Disabled profiles SHALL explicitly send `thinking.type=disabled` without an effort.

#### Scenario: Thinking enabled with effort level
- **WHEN** `send_message` is called with `thinking_mode = "adaptive"` and `thinking_effort = "high"`
- **THEN** the request body includes `"thinking":{"type":"adaptive","display":"summarized"}`, `"output_config":{"effort":"high"}` and uses the independently resolved output budget

#### Scenario: Thinking disabled (absent config)
- **WHEN** the resolved profile has no valid thinking effort
- **THEN** the request body includes `thinking.type=disabled` without output_config and uses the independently resolved output budget

#### Scenario: Thinking disabled (unrecognized effort)
- **WHEN** an agent type config has an unrecognized `thinking_effort` value
- **THEN** the system treats it as disabled
