## ADDED Requirements

### Requirement: Exception-safe OpenAI SSE transport and non-blocking search dispatch
`openai_transport.cpp` SHALL catch `nlohmann::json::exception` and validate JSON field types inside `parse_openai_event`, accept both `"data: "` and space-free `"data:"` SSE lines, and free `curl_slist` request headers without leaking. `search_provider.cpp::dispatch_web_search` SHALL NOT hold `g_dispatch_mutex` across `std::future` destruction, SHALL validate config field types before `.get<std::string>()`, SHALL serialize results with `error_handler_t::replace`, and SHALL guarantee `curl_global_init` via `std::call_once`.

#### Scenario: Malformed OpenAI SSE field types and space-free data prefix are handled safely
- **WHEN** an OpenAI SSE chunk arrives as `data:{"choices":[{"delta":{"content":123}}]}` or `data:{"choices":[{"delta":{"content":"ok"}}]}`
- **THEN** the space-free `"data:"` line is parsed, invalid field types do not throw into libcurl, and `curl_slist` headers are freed when the request completes.

#### Scenario: Timed-out search provider does not lock out concurrent callers
- **WHEN** one search provider blocks until timeout inside `dispatch_web_search`
- **THEN** `g_dispatch_mutex` is not held during provider execution or `std::future` teardown, allowing concurrent search dispatches to proceed without blocking for 60 seconds.
