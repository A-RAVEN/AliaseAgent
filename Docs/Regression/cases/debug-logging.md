# debug-logging

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-1836a87af26a2224.9d38dc62bcbf7c98 TRACE enabled via environment variable

**LOG_TRACE log level** · 主规格

- **WHEN** the process starts with `ALIASAGENT_LOG_LEVEL=trace`
- **AND** `Logger::init()` is called
- **THEN** `LOG_TRACE` messages are written to the log file
- **AND** `LOG_INFO` messages continue to be written

### S-c9430a4e8849f33d.343df4ee987e6a28 Default level is INFO

**LOG_TRACE log level** · 主规格

- **WHEN** `ALIASAGENT_LOG_LEVEL` is not set
- **AND** `Logger::init()` is called
- **THEN** `LOG_TRACE` messages are suppressed (not written to the log file)

### S-2ac5aa0ce675f0d3.8694096915bc5480 Invalid level value

**LOG_TRACE log level** · 主规格

- **WHEN** `ALIASAGENT_LOG_LEVEL` is set to an unrecognized value (e.g., "debug")
- **THEN** Logger defaults to INFO level

### S-4296f9f32a9b1171.0792c42c4bfa47da TRACE disabled — no allocation in hot path

**Lazy log message evaluation** · 主规格

- **WHEN** log level is INFO (TRACE disabled)
- **AND** code calls `LOG_TRACE("expensive " + expensive_string_computation())`
- **THEN** `expensive_string_computation()` is NOT called
- **AND** no string concatenation or allocation occurs

### S-bc7fb7ba314a3467.a30145b7df9b0a64 TRACE enabled — message evaluated normally

**Lazy log message evaluation** · 主规格

- **WHEN** log level is TRACE
- **AND** code calls `LOG_TRACE("message: " + value)`
- **THEN** the message is evaluated and written to the log file

### S-5e21a87a0bf1dbe7.1b6fe3db4f2d8392 Log file exceeds 10MB

**Log rotation on init** · 主规格

- **WHEN** `Logger::init()` is called and `sidecar.log` is > 10MB
- **THEN** the file is renamed to `sidecar.1.log`
- **AND** existing `sidecar.1.log` is renamed to `sidecar.2.log`
- **AND** `sidecar.3.log` is deleted if it exists

### S-572ad3ce38e979e4.dcc8f3d661188c80 Log file under 10MB

**Log rotation on init** · 主规格

- **WHEN** `Logger::init()` is called and `sidecar.log` is < 10MB
- **THEN** no rotation occurs; new log entries are appended

### S-9ec2f0f021415d3b.16dacdd29b0845e6 HTTP 400 error with JSON body

**API error response body logging** · 主规格

- **WHEN** `curl_easy_perform` completes with HTTP 400
- **AND** the response body is `{"error":{"message":"Invalid model"}}`
- **THEN** `LOG_ERR("API error body: {"error":{"message":"Invalid model"}}")` is written

### S-8af5aa4dc698d6f4.be2a19a99b0265ae Response body truncated at 2048 bytes

**API error response body logging** · 主规格

- **WHEN** the response body exceeds 2048 bytes
- **THEN** only the first 2048 bytes are logged, with "..." appended

### S-b543d78208d48ce3.9e83d8880c82ef60 Raw body buffer bounded at 64KB

**API error response body logging** · 主规格

- **WHEN** the streaming response body exceeds 64KB during SSE parsing
- **THEN** the `raw_body` buffer stops accumulating (but SSE parsing continues normally)

### S-a04286d0e0f9728a.4b3ec1bdf7dfb2e6 Non-SSE error response captured

**Raw body capture in write callback** · 主规格

- **WHEN** the API returns a plain JSON error (not SSE-formatted)
- **THEN** the raw JSON is captured in the `raw_body` buffer and logged on HTTP ≥ 400

### S-afb4e41f0687a5f9.f2e31d6a0c22586e SSE streaming response captured

**Raw body capture in write callback** · 主规格

- **WHEN** the API returns normal SSE streaming data
- **AND** HTTP status is 200
- **THEN** the `raw_body` buffer accumulates but is NOT logged (no error condition)
