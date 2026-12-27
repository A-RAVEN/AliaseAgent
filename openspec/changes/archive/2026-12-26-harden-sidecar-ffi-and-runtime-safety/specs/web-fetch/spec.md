## MODIFIED Requirements

### Requirement: Curl fallback size protection
The curl fallback path SHALL use `CURLOPT_MAXFILESIZE` (10MB) to reject responses whose Content-Length exceeds the limit before transfer begins, AND SHALL enforce the same 10MB cap on accumulated decompressed bytes inside `fetch_write_callback` so chunked or compressed responses without a truthful `Content-Length` cannot buffer unbounded memory. When `fetch_write_callback` aborts transfer due to exceeding the 10MB limit (`CURLE_WRITE_ERROR` with overflow flag), `web_fetch` SHALL map the rejection through `describe_fetch_size_rejection(CURLE_FILESIZE_EXCEEDED, -1, url)` so the error message explicitly states the 10MB limit, unknown declared size, that the body was not delivered, and the requested URL.

**越界必须可见且可恢复**（并入 `truncation-visibility` 的总规则）：当响应因为体积被拒（Content-Length 或流式解压体积超过 10MB 上限）时，`web_fetch` 返回的错误说明 SHALL 写明：①这是因为体积上限而不是网络故障；②上限是多少、以及服务端声明的体积是多少（读不到就说明读不到）；③被拒的响应体**没有**被读取。错误说明里 SHALL 含本次实际请求的网址。

#### Scenario: Response with large Content-Length rejected

- **WHEN** the curl fallback fetches a URL whose server responds with `Content-Length: 50000000` (50MB)
- **THEN** curl SHALL abort before downloading the body, and `web_fetch` SHALL return an error

#### Scenario: Normal page under limit fetched fully

- **WHEN** the curl fallback fetches a 500KB HTML page
- **THEN** the full response body SHALL be received and processed without truncation

#### Scenario: Chunked or compressed response exceeding 10MB decompressed limit is aborted

- **WHEN** the curl fallback fetches a chunked or compressed response (no truthful Content-Length) that yields more than 10MB of decompressed bytes
- **THEN** `fetch_write_callback` SHALL abort the transfer and `web_fetch` SHALL return a size-rejection error naming the 10MB limit and requested URL instead of buffering unbounded memory

#### Scenario: 体积被拒时的说明要指名上限与网址

- **WHEN** 响应因为 Content-Length 或流式解压体积超过 10MB 而被拒
- **THEN** 错误说明 SHALL 含上限（10MB）、服务端声明的体积（未知时注明未知）、以及本次请求的网址；只回 `Fetch failed: <libcurl 英文原文>` SHALL 算不满足本场景

#### Scenario: 正文超预览阈值时交付 spill 引用而不是硬切

- **WHEN** `web_fetch` 抓回的正文长度超过 `preview_chars × 2`（`spill.preview_chars`，默认 1000）
- **THEN** 模型可见正文 SHALL 为"头 `preview_chars` 字符 + 省略说明（含省略字节数、总量、spill 引用与 `read_spill` 读回参数）+ 尾 `preview_chars` 字符"，末尾另带一行 spill 引用；SHALL NOT 出现"只保留前 N 个字符、不交代略去多少与如何取回"的形态（旧 业务进程侧 2000 字符硬切连同其三个点标记废除）

#### Scenario: 通用截断的再取入口带网址

- **WHEN** `web_fetch` 的结果正文超过通用截断阈值，被替换成"头 + 尾 + 标记"
- **THEN** 标记里 SHALL 含本次抓取的网址（`refetch via web_fetch "<网址>"` 这样的可执行形态）；`web_fetch` 的输入参数没有 `path`，因此 SHALL NOT 依赖 `path` 来拼这个入口

## ADDED Requirements

### Requirement: Unconditional strict SSRF URL parsing, attribute-aware HTML stripping, and wide Windows paths
`web_fetch` SHALL execute URL authority parsing and literal IPv4/IPv6/`localhost` SSRF pre-flight validation unconditionally before both the crawl4ai and curl fallback paths. Authority parsing SHALL reject embedded backslashes (`\`), strip `userinfo@` using the last `@`, preserve bracketed IPv6 literals (`[::1]`, `[::]`), and block `::/128` (unspecified IPv6) in `is_blocked_ipv6`. `strip_html_tags` SHALL strip `<script ...>` and `<style ...>` bodies even when opening tags carry HTML attributes. Windows script path resolution SHALL use wide-character Win32 APIs and wide file existence checks, and SHALL reuse the verified cached Python binary name.

#### Scenario: Userinfo SSRF bypass, backslash authority, and IPv6 loopback/unspecified literals are blocked unconditionally
- **WHEN** `web_fetch` is given `http://example.com@127.0.0.1/`, `http://127.0.0.1\@example.com/`, `http://[::1]/`, or `http://[::]/` (whether or not Python is available)
- **THEN** pre-flight validation blocks the request before any network or subprocess connection is attempted.

#### Scenario: Attributed script and style tags are stripped cleanly
- **WHEN** HTML contains `<script type="text/javascript">secret()</script>` or `<style media="screen">.a{color:red}</style>`
- **THEN** `strip_html_tags` removes the entire script/style block content and preserves surrounding visible text.
