# web-fetch

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-7683e78f78e6cfd0.a3dee882c9b36a0a Successful fetch with crawl4ai

**Web fetch via crawl4ai subprocess** · 主规格

- **WHEN** `web_fetch` is called with `{"url": "https://example.com/article"}`
- **THEN** the C++ sidecar SHALL launch `fetch_worker.py` as a subprocess, write the JSON request to its stdin, read the JSON response from its stdout, and return `{"ok":true, "url":"https://example.com/article", "title":"Article Title", "content":"# Clean Markdown..."}`

### S-b717ad5af15a3312.300d765c0b7d62a3 Markdown output quality

**Web fetch via crawl4ai subprocess** · 主规格

- **WHEN** a page with navigation, footer, sidebar, and article body is fetched via crawl4ai
- **THEN** the returned `content` SHALL be clean Markdown focused on the main article body. The content SHALL NOT include verbatim copies of navigation menus, footer links, or sidebar text in their entirety.

### S-d10f2451bd0bed91.2a16de7659812664 Page title extracted

**Web fetch via crawl4ai subprocess** · 主规格

- **WHEN** a page with `<title>Example Page</title>` is fetched via crawl4ai
- **THEN** the response SHALL include `"title":"Example Page"` extracted from page metadata

### S-68004c2ae6fb3c83.6cdf1ecf6f3502a6 Missing title

**Web fetch via crawl4ai subprocess** · 主规格

- **WHEN** a page without a title (or where crawl4ai cannot extract one) is fetched
- **THEN** the response SHALL include `"title":""` (empty string, not null)

### S-f330297a615bbf57.76648eca2cafcf00 Literal private IPv4 blocked

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `http://192.168.1.1/admin`
- **THEN** the URL is parsed, the hostname `192.168.1.1` is recognized as a literal IPv4 address, the IP matches the blocklist, and the request is rejected with `{"ok":false,"error":"Fetch failed: internal address not allowed"}` without spawning a subprocess

### S-f89a15e6847b2f8a.0588fff0734adb8c Literal loopback IPv6 blocked

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `http://[::1]:8080/admin`
- **THEN** the hostname `::1` is recognized as a literal IPv6 address, matches the blocklist, and the request is rejected without spawning a subprocess

### S-e48967c0ac267500.9b68b3dbe211dc31 DNS-resolved private IP blocked

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `http://internal.example.com` and DNS resolves `internal.example.com` to `10.0.0.5`
- **THEN** the C++ sidecar SHALL resolve the hostname via `getaddrinfo`, check the resolved IP `10.0.0.5` against the blocklist, and reject the request without spawning a subprocess

### S-afb217b8d0fb0d84.b947b7647366b9da DNS rebinding mitigated

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `http://127.0.0.1.nip.io/` and DNS resolves to `127.0.0.1`
- **THEN** the C++ sidecar SHALL check the resolved IP `127.0.0.1` against the blocklist, detect it is in `127.0.0.0/8`, and reject the request

### S-8740e183d9ce467e.7a738bc9d4f23062 Public IP allowed

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `https://docs.旧界面框架.dev/get-started`
- **THEN** all resolved IPs pass the blocklist check and the subprocess is spawned normally

### S-dff960641ddcab20.59344abe4075c2c9 file:// scheme blocked

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `file:///etc/passwd`
- **THEN** the scheme validation SHALL reject it with `{"ok":false,"error":"Fetch failed: URL scheme not allowed"}`

### S-7d6a9402c31ffa87.4510510c21792fd1 Localhost hostname blocked

**SSRF protection — pre-spawn IP validation** · 主规格

- **WHEN** `web_fetch` is called with `http://localhost:8080/admin`
- **THEN** the hostname check SHALL reject it with `{"ok":false,"error":"Fetch failed: internal address not allowed"}`

### S-050b594e362ea6c0.df51c159b045dd2f Page JS fetch to private IP blocked

**JavaScript sub-request SSRF mitigation** · 主规格

- **WHEN** a page loaded via crawl4ai contains JavaScript that calls `fetch("http://192.168.1.1/admin")`
- **THEN** the Playwright `page.route()` interceptor SHALL abort the request, and the response content SHALL NOT include data from the internal endpoint

### S-804e47f31e509a80.edfa5d2c038e25d6 Page JS fetch to cloud metadata blocked

**JavaScript sub-request SSRF mitigation** · 主规格

- **WHEN** a page loaded via crawl4ai contains JavaScript that calls `fetch("http://169.254.169.254/latest/meta-data/")`
- **THEN** the Playwright route interceptor SHALL abort the request

### S-3b929822366a2ad6.10ab4044c07c877c Python available — uses crawl4ai

**Python availability detection and fallback** · 主规格

- **WHEN** `python3` or `python` is found on PATH at sidecar startup
- **THEN** `web_fetch` SHALL use the subprocess path for all fetch requests

### S-4c14715796904b0e.412a83294ab62e64 Python unavailable — falls back to curl

**Python availability detection and fallback** · 主规格

- **WHEN** neither `python3` nor `python` is found on PATH at sidecar startup
- **THEN** `web_fetch` SHALL use the existing curl-based implementation, and SHALL log an info message recommending `pip install crawl4ai` for better quality

### S-e2de4dddc7059027.d5c0921a989354a5 Subprocess failure triggers fallback

**Python availability detection and fallback** · 主规格

- **WHEN** the Python subprocess exits with non-zero code or cannot be launched
- **THEN** `web_fetch` SHALL fall back to the curl-based implementation for that specific request, and SHALL log a warning with the subprocess error details

### S-b29d169959d08a34.bebb7e1f9a20fb8f Subprocess completes within timeout

**Subprocess timeout and process-tree cleanup** · 主规格

- **WHEN** crawl4ai completes the fetch within 30 seconds
- **THEN** the result SHALL be read from stdout, the process handles SHALL be closed, and the result returned normally

### S-512139485bebae39.c239ba2ac098a7f1 Subprocess exceeds timeout — entire tree killed

**Subprocess timeout and process-tree cleanup** · 主规格

- **WHEN** the Python subprocess has not returned a result after 30 seconds
- **THEN** the Python process and all its descendant processes (including Chromium) SHALL be forcibly terminated, all handles SHALL be cleaned up, and `web_fetch` SHALL fall back to the curl implementation with a warning logged

### S-afc667ea3c0d7eeb.5e04ac2eb2405c5e Process tree cleanup on normal exit

**Subprocess timeout and process-tree cleanup** · 主规格

- **WHEN** the subprocess exits normally
- **THEN** the system SHALL close all pipe handles and wait for the process to be reaped (preventing zombie processes)

### S-5a34fd1bdfaed9f5.beb64f0074f44b6d Large stdout does not deadlock

**Concurrent pipe reading (deadlock prevention)** · 主规格

- **WHEN** the subprocess writes >4KB to stdout (e.g., a 45KB JSON result for a large page)
- **THEN** the parent process SHALL read stdout data concurrently via non-blocking I/O, the subprocess SHALL NOT block on stdout write, and the full output SHALL be captured

### S-a4666ec1ee3c323a.6eacc89a1efe4ff8 Large stderr does not deadlock

**Concurrent pipe reading (deadlock prevention)** · 主规格

- **WHEN** the subprocess writes >4KB to stderr (e.g., environment variable dump + progress logs)
- **THEN** the parent process SHALL read stderr data concurrently via non-blocking I/O, the subprocess SHALL NOT block on stderr write

### S-5b9475ec2f5831a6.89a035c9704030c9 Final drain after process exit

**Concurrent pipe reading (deadlock prevention)** · 主规格

- **WHEN** the subprocess exits and there is still data in the stdout or stderr pipe buffer
- **THEN** the system SHALL read all remaining data from both pipes before closing handles and processing the result

### S-b87d02d9b54583c4.0d817c5e3b32e484 Final drain after timeout kill

**Concurrent pipe reading (deadlock prevention)** · 主规格

- **WHEN** the subprocess is killed after timeout and there is partial data in the pipe buffer
- **THEN** the system SHALL read all available remaining data from both pipes before closing handles

### S-88ecf295a99636c0.676d4a278b025447 Successful fetch logs stderr at DEBUG

**Subprocess stderr capture** · 主规格

- **WHEN** the subprocess completes successfully and produced stderr output (e.g., crawl4ai progress logs)
- **THEN** the stderr content SHALL be logged via LOG_DEBUG with prefix "web_fetch: subprocess stderr:"

### S-796343708f5664a7.30f2b5dec468a205 Failed fetch logs stderr at WARN

**Subprocess stderr capture** · 主规格

- **WHEN** the subprocess exits with non-zero code or times out
- **THEN** the stderr content SHALL be logged via LOG_WARN with prefix "web_fetch: subprocess stderr:"

### S-4525c8a3950dc283.c10fa0236a0d8b71 Orphaned descendant does not hang stderr read

**Subprocess stderr capture** · 主规格

- **WHEN** the subprocess is killed but a Chromium descendant still holds the stderr write end
- **THEN** the non-blocking stderr read SHALL return available data without blocking indefinitely

### S-0f9c468c2000adfb.31ff72fb89357e76 Response with large Content-Length rejected

**Curl fallback size protection** · 主规格

- **WHEN** the curl fallback fetches a URL whose server responds with `Content-Length: 50000000` (50MB)
- **THEN** curl SHALL abort before downloading the body, and `web_fetch` SHALL return an error

### S-e87ef7c6f6879116.f23ccaab8d0c9fc3 Normal page under limit fetched fully

**Curl fallback size protection** · 主规格

- **WHEN** the curl fallback fetches a 500KB HTML page
- **THEN** the full response body SHALL be received and processed without truncation

### S-1d75cca89e56ddaf.fc119a7bf61612c2 Chunked or compressed response exceeding 10MB decompressed limit is aborted

**Curl fallback size protection** · 主规格

- **WHEN** the curl fallback fetches a chunked or compressed response (no truthful Content-Length) that yields more than 10MB of decompressed bytes
- **THEN** `fetch_write_callback` SHALL abort the transfer and `web_fetch` SHALL return a size-rejection error naming the 10MB limit and requested URL instead of buffering unbounded memory

### S-4799f11225a38550.d04960f7af448c99 体积被拒时的说明要指名上限与网址

**Curl fallback size protection** · 主规格

- **WHEN** 响应因为 Content-Length 或流式解压体积超过 10MB 而被拒
- **THEN** 错误说明 SHALL 含上限（10MB）、服务端声明的体积（未知时注明未知）、以及本次请求的网址；只回 `Fetch failed: <libcurl 英文原文>` SHALL 算不满足本场景

### S-8b0cace0506d27b1.04ac2327b34663be 正文超预览阈值时交付 spill 引用而不是硬切

**Curl fallback size protection** · 主规格

- **WHEN** `web_fetch` 抓回的正文长度超过 `preview_chars × 2`（`spill.preview_chars`，默认 1000）
- **THEN** 模型可见正文 SHALL 为"头 `preview_chars` 字符 + 省略说明（含省略字节数、总量、spill 引用与 `read_spill` 读回参数）+ 尾 `preview_chars` 字符"，末尾另带一行 spill 引用；SHALL NOT 出现"只保留前 N 个字符、不交代略去多少与如何取回"的形态（旧 业务进程侧 2000 字符硬切连同其三个点标记废除）

### S-0d58049a0bb2300b.81604d77610a88ff 通用截断的再取入口带网址

**Curl fallback size protection** · 主规格

- **WHEN** `web_fetch` 的结果正文超过通用截断阈值，被替换成"头 + 尾 + 标记"
- **THEN** 标记里 SHALL 含本次抓取的网址（`refetch via web_fetch "<网址>"` 这样的可执行形态）；`web_fetch` 的输入参数没有 `path`，因此 SHALL NOT 依赖 `path` 来拼这个入口

### S-e756150a6c5b6b1e.b3f39d72f5d68768 Worker rejects non-HTTP URL

**Python worker URL validation** · 主规格

- **WHEN** fetch_worker.py receives `{"url": "file:///etc/passwd"}`
- **THEN** the worker SHALL return `{"ok":false,"error":"URL scheme not allowed"}` without calling crawl4ai

### S-ba7803070608a891.c347c0c561eccfbe Worker passes valid URL through

**Python worker URL validation** · 主规格

- **WHEN** fetch_worker.py receives `{"url": "https://example.com"}`
- **THEN** the worker SHALL proceed with crawl4ai extraction normally

### S-3168155c330bf1ec.094ed98455af20e1 Script found in development layout

**Worker script discovery** · 主规格

- **WHEN** the sidecar DLL/SO is located at `<project>/build/windows/x64/runner/Debug/sidecar.dll`
- **THEN** the sidecar SHALL find `fetch_worker.py` at `<project>/scripts/fetch_worker.py`

### S-8d5188742b4f1001.38e61f9a0491a682 Script found in installed layout

**Worker script discovery** · 主规格

- **WHEN** the sidecar is installed to `<prefix>/lib/sidecar.dll` or `<prefix>/lib/sidecar.so`
- **THEN** the sidecar SHALL find `fetch_worker.py` at `<prefix>/share/aliasagent/scripts/fetch_worker.py`

### S-b07e6de780ce7e1f.34d6339c21abd0c9 Tool definition has only url parameter

**Tool definition simplified** · 主规格

- **WHEN** the tool definitions are built for the model
- **THEN** `web_fetch` SHALL have a single required parameter `url` of type string

### S-43466b323b78839e.26c6493954ed8dc6 URL echoed in response

**Response URL echo** · 主规格

- **WHEN** `web_fetch` is called with `{"url": "https://example.com/page"}`
- **THEN** the success response SHALL include `"url":"https://example.com/page"`

### S-ad91ed91948be86f.25e41dfafe3f8da5 短正文完整内联且不出现省略字样

**web_fetch 结果交付给模型的形态** · 主规格

- **WHEN** `web_fetch` 抓回 800 字符的正文（默认配置，阈值 1000×2）
- **THEN** 模型可见正文 SHALL 含全部 800 字符，且 SHALL NOT 含"省略"字样

### S-54ac6c323662089d.40c1d7dc8302f726 长正文的取回入口在最后一行

**web_fetch 结果交付给模型的形态** · 主规格

- **WHEN** `web_fetch` 抓回 19,806 字符的正文（用例构造值，规模取自提案时点在真机日志观察过的被切样本）
- **THEN** 模型可见正文最后一行 SHALL 是带引用与 `read_spill` 参数的 spill 引用行；模型按该引用调用 `read_spill` SHALL 能读回头尾之外的中间段原文

### S-608ce29cb1329feb.60355824e3f19735 引用行随请求体重放不被掐断

**web_fetch 结果交付给模型的形态** · 主规格

- **WHEN** 会话重放一轮历史 `web_fetch` 调用、其正文再次经过通用省略处理
- **THEN** 交付的 `tool_result` 正文 SHALL 仍含可辨认的 spill 引用信息（`[spill refs:` 标记被保留或被"中间的原文可用 read_spill 读回"的尾注指到）

### S-3fc2cccfd2c862b5.0001d17dc79b8891 卡片与模型拿同一份字符串

**web_fetch 结果交付给模型的形态** · 主规格

- **WHEN** 渲染一轮长正文 `web_fetch` 的结果卡片
- **THEN** 卡片内容项拿到的文本 SHALL 与发给模型的正文为同一字符串（同为预览加引用行形态）；卡片结果行的 200 字符折叠摘要按第 5 项处理——它显示的是这份字符串的开头，不另取第二份正文

### S-e0f52dbcb0114b63.7855f704ece27688 Userinfo SSRF bypass, backslash authority, and IPv6 loopback/unspecified literals are blocked unconditionally

**Unconditional strict SSRF URL parsing, attribute-aware HTML stripping, and wide Windows paths** · 主规格

- **WHEN** `web_fetch` is given `http://example.com@127.0.0.1/`, `http://127.0.0.1\@example.com/`, `http://[::1]/`, or `http://[::]/` (whether or not Python is available)
- **THEN** pre-flight validation blocks the request before any network or subprocess connection is attempted.

### S-10bec556a70079c3.3a85a46c7ade3ce4 Attributed script and style tags are stripped cleanly

**Unconditional strict SSRF URL parsing, attribute-aware HTML stripping, and wide Windows paths** · 主规格

- **WHEN** HTML contains `<script type="text/javascript">secret()</script>` or `<style media="screen">.a{color:red}</style>`
- **THEN** `strip_html_tags` removes the entire script/style block content and preserves surrounding visible text.

### S-f4700cc0a2e96ff4.7270fe6116066bed 未配置搜索服务时仍可使用 `web_fetch`

**`web_fetch` 工具可用性不依赖搜索后端配置** · decouple-web-fetch-and-clarify-search-availability (ADDED)

- **WHEN** 配置中未配置任何 `search` 后端（或 `ensure_search_infra` 初始化失败），且模板包含 `web_fetch`
- **THEN** 动态工具目录 SHALL 隐藏 `web_search`，同时保留 `web_fetch`；模型在获准工作路径下调用 `web_fetch` 读取公开网址时 SHALL 正常执行，访问内网/回环地址时 SHALL 仍被既有 SSRF 规则拒绝
