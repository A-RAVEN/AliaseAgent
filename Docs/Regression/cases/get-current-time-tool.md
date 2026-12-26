# get-current-time-tool

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-12bd500fbb5d6e92.5d83dfd4c3078600 AI queries current time successfully

**AI can query current time** · 主规格

- **WHEN** the AI calls `get_current_time` with no arguments
- **THEN** the system SHALL return `{"ok":true,"datetime":"<ISO 8601>","date":"<YYYY-MM-DD>","time":"<HH:MM:SS>","timezone":"<offset>"}`

### S-a16d202bb0dfb18a.aa35ff00e8608333 Tool is always available

**AI can query current time** · 主规格

- **WHEN** the tool definitions are built
- **THEN** `get_current_time` SHALL be included regardless of configuration
