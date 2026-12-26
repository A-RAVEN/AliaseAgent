# http-client-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-bf8130a40ce81060.f89435ac4582b50c Request includes required headers

**HTTP request construction** · 主规格

- **WHEN** build_request constructs an HTTP request
- **THEN** the request includes headers: x-api-key, anthropic-version: 2023-06-01, content-type: application/json

### S-0d1102b9dc2cc375.e94a0ec59e3ea7e2 Request body includes all fields

**HTTP request construction** · 主规格

- **WHEN** build_request constructs an HTTP request with all fields present
- **THEN** the JSON body includes model, messages, system, tools, stream:true, and the supplied max_tokens when specified

### S-19e7c41752a3ba6a.7aa02382561179e9 Optional fields omitted when empty

**HTTP request construction** · 主规格

- **WHEN** system is empty/null or tools is empty/null
- **THEN** the corresponding field is excluded from the JSON body

### S-5fe137b10bbec4a5.8388d7b27db395f2 Default base_url

**HTTP request construction** · 主规格

- **WHEN** base_url is empty or null
- **THEN** the URL defaults to `https://api.anthropic.com/v1/messages`

### S-3b606b1f8eb54051.5f06ec8ac901084d Empty API key

**API key validation** · 主规格

- **WHEN** send_message is called with an empty or null api_key
- **THEN** on_done(0, "", "") is called immediately with code 0
- **AND** no HTTP request is made (returns 1 without reaching ModelGateway)

### S-192418d4ed5eb344.188e12442993de37 Invalid messages_json

**Input JSON validation** · 主规格

- **WHEN** send_message receives messages_json that is not valid JSON
- **THEN** on_done(-1, "Invalid messages JSON", "") is called before any HTTP request

### S-8cba10545bdeffdb.46ac74f667276a28 Invalid tools_json

**Input JSON validation** · 主规格

- **WHEN** send_message receives tools_json that is not valid JSON
- **THEN** on_done(-1, "Invalid tools JSON", "") is called before any HTTP request

### S-71368e28a6c9038b.5e853b751157e412 Request IDs are unique and increasing

**Request ID generation** · 主规格

- **WHEN** multiple send_message calls are made
- **THEN** each returns a distinct integer greater than the previous

### S-afa73efea6144884.561db45a7adf03ee HTTP 401 Unauthorized

**HTTP 401 handling** · 主规格

- **WHEN** the API returns HTTP 401
- **THEN** on_done is called with code -1 and error "Authentication failed — invalid API key"

### S-64c3e82bb037c9d4.cf85526078b8d0fe HTTP 500 Server Error

**Non-200 HTTP response handling** · 主规格

- **WHEN** the API returns HTTP 500
- **THEN** on_done is called with code -1 and error "API returned HTTP 500"

### S-43019d984f34d642.1021c651419cf801 Other HTTP errors (403, 429, 502, 503)

**Non-200 HTTP response handling** · 主规格

- **WHEN** the API returns any HTTP status >= 400 (except 401)
- **THEN** on_done is called with code -1 and error "API returned HTTP <code>"
