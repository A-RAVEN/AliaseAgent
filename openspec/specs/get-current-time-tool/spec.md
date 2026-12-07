# Get Current Time Tool — Spec

## Purpose

规定模型可用的 get_current_time 工具的调用与返回契约，包括无参数调用、本地日期和时间、时区偏移及 ISO 8601 日期时间格式。该工具始终注册。

## Requirements

### Requirement: AI can query current time
The system SHALL provide a `get_current_time` tool that returns the current date, time, and timezone in ISO 8601 format.

#### Scenario: AI queries current time successfully
- **WHEN** the AI calls `get_current_time` with no arguments
- **THEN** the system SHALL return `{"ok":true,"datetime":"<ISO 8601>","date":"<YYYY-MM-DD>","time":"<HH:MM:SS>","timezone":"<offset>"}`

#### Scenario: Tool is always available
- **WHEN** the tool definitions are built
- **THEN** `get_current_time` SHALL be included regardless of configuration
