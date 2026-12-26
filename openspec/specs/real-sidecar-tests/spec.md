## Purpose

> **禁止额外采集对话数据。** 涉及真实对话时，只用现有 CLI 逐一核对原群相关成员的「真实上下文」与已有记录。禁止另开监听、轮询抓取、埋点、另存快照、导出正文或复制数据库。截图只验界面，禁止只凭前端消息或截图判断对话过程。

约束真实动态库的 FFI 调用：符号解析、ping、错误形状都符合约定。测试使用上下文夹具验证工作区与文件接口，并通过单独启用的真实窗口测试观察文件搜索和编辑工具的端到端行为。

## Requirements

### Requirement: 真实动态库测试使用上下文夹具

真实动态库测试 SHALL 在调用上下文接口前通过 `create_context` 取得有效句柄，并在返回 `created:true` 时设置工作区；`created:false` 表示 C++ 状态仍在，SHALL NOT 重复覆盖工作区。`ping`、`browser_available`、`ensure_search_infra`、`get_search_providers` SHALL 继续按机器级接口直接调用，不得为了测试伪造默认上下文。

#### Scenario: 同一进程恢复上下文不重复初始化

- **WHEN** 测试用同一句柄连续调用两次 `create_context`
- **THEN** 第二次返回 `created:false`，且第一次设置的工作区与文件版本记录仍然保留

#### Scenario: 机器级接口先于任何上下文也能调用

- **WHEN** 测试进程尚未创建任何上下文时调用 `ping` 或 `ensure_search_infra("{}")`
- **THEN** 调用 SHALL 按其既有契约返回，SHALL NOT 报 `unknown_context`

### Requirement: ping FFI call returns pong
The system SHALL verify that `ping` FFI function returns "pong", confirming basic FFI bridge connectivity.

#### Scenario: ping returns pong
- **WHEN** `ping` is called via FFI
- **THEN** the function returns the string "pong"

### Requirement: set_workspace FFI call succeeds
The system SHALL verify that `set_workspace` FFI function can be called and returns a valid result.

#### Scenario: set valid workspace directory
- **WHEN** `set_workspace` is called with a valid directory path
- **THEN** the function returns without crash and the return value is a non-null string

### Requirement: read_file FFI call returns correct content
The system SHALL verify that `read_file` FFI function can read a known file and return correct content.

#### Scenario: read existing text file
- **WHEN** `read_file` is called with the path to `rust/core-host/Cargo.toml`
- **THEN** the return JSON contains `"ok":true` and content contains the string "aliasagent-core"

### Requirement: list_dir FFI call returns JSON array
The system SHALL verify that `list_dir` FFI function can list a known directory.

#### Scenario: list project test directory
- **WHEN** `list_dir` is called with the path to `test/unit/`
- **THEN** the return JSON contains `"ok":true` and content is a valid JSON array containing `sidecar_bridge_test`

### Requirement: ensure_search_infra returns ok without hanging
The system SHALL verify that `ensure_search_infra("{}")` completes within 5 seconds and returns success.

#### Scenario: empty config returns ok
- **WHEN** `ensure_search_infra` is called with empty config `"{}"`
- **THEN** the function returns within 5 seconds and the response JSON contains `"ok":true`

### Requirement: get_search_providers returns valid JSON
The system SHALL verify that `get_search_providers` returns a parseable JSON array.

#### Scenario: get providers after init
- **WHEN** `get_search_providers` is called after `ensure_search_infra("{}")`
- **THEN** the function returns a valid JSON array (may be empty if no providers configured)

### Requirement: sidecar DLL loads without missing dependencies
The system SHALL verify that `DynamicLibrary.open('sidecar.dll')` succeeds.

#### Scenario: DLL loads successfully
- **WHEN** `DynamicLibrary.open` is called with the path to `sidecar.dll`
- **THEN** no `ArgumentError` is thrown, indicating all DLL dependencies are resolved, and `read_file` symbol can be looked up

### Requirement: web_fetch SSRF pre-spawn check blocks internal IPs
The system SHALL verify that `web_fetch` rejects internal/private IP addresses at the SSRF pre-spawn check stage, without making any network request.

#### Scenario: Literal private IPv4 blocked
- **WHEN** `web_fetch` is called with `{"url":"http://192.168.1.1/"}`
- **THEN** the function returns `{"ok":false}` with an error containing "internal address" or "not allowed", without spawning a subprocess or making a network request

#### Scenario: Loopback blocked
- **WHEN** `web_fetch` is called with `{"url":"http://127.0.0.1:8080/"}`
- **THEN** the function returns an SSRF error

#### Scenario: file:// scheme blocked
- **WHEN** `web_fetch` is called with `{"url":"file:///etc/passwd"}`
- **THEN** the function returns a scheme error containing "not allowed"

#### Scenario: localhost hostname blocked
- **WHEN** `web_fetch` is called with `{"url":"http://localhost/admin"}`
- **THEN** the function returns an SSRF error containing "internal address"

### Requirement: read_file requires set_workspace first
The system SHALL create or ensure a context and call `set_workspace` **on that same context** before `read_file` or `list_dir` in all tests, as these functions resolve paths relative to that context's workspace directory. Calling `set_workspace` on one context SHALL NOT initialize another context.

#### Scenario: read_file after set_workspace
- **WHEN** a context is created, `set_workspace` is called with the project root on that context, then `read_file` is called with `rust/core-host/Cargo.toml` on the same context
- **THEN** the file content is returned successfully

#### Scenario: Another context is not implicitly initialized
- **WHEN** context 甲 has a workspace but context 乙 was only created and never initialized
- **THEN** `read_file` on 乙 SHALL NOT resolve paths using 甲's workspace; it SHALL report that 乙's workspace is unset

### Requirement: Live tests are window-based integration tests (规范形态)
文件工具 live 测试 SHALL 由 CLI 在真实应用内发起，通过同一数据根的桌面窗口验证流式回答和工具卡片。缺少专用配置或 API 不可用时 SHALL 说明跳过原因，不得回退到其他端点。默认测试不得触发在线请求。

#### Scenario: Window-based live run is visible
- **WHEN** the window-based live suite is run on a desktop device
- **THEN** the full app renders in a real window and the model's streaming reply / tool cards are visible on screen

#### Scenario: Default run excludes live tests
- **WHEN** the test suite runs without the live flag
- **THEN** `live`-tagged tests are reported as skipped with the configured reason

#### Scenario: Missing config skips gracefully
- **WHEN** the live suite runs without a complete config (api_key, base_url, or model missing) or the API is unavailable
- **THEN** the suite skips with a clear reason rather than failing or firing calls against a wrong default endpoint

### Requirement: Live tests cover file search/edit tools end-to-end in the window
窗口版 live 套件SHALL 通过真实模型在真实应用窗口中驱动真实 sidecar，覆盖 add-file-tools 能力：`glob_file`、`grep_file`、批量 `edits` 数组形式的 `edit_file`，以及唯一匹配拒绝路径。断言 SHALL 通过 UI 状态（`ToolCallCard` 出现且 `done`、必要时捕获 `error`）+ `ToolCallActivity.input`（工具参数，如 `edits` 数组长度）+ 文件最终状态（line/comment-token 锚定，不做全局子串计数）。套件 SHALL 包含四个场景：自然多工具、批量 edits 数组、唯一匹配拒绝/自愈、glob_file 专项。

#### Scenario: Natural multi-tool completion
- **WHEN** the model is asked (through the CLI) to find and replace all TODO comments using the file tools
- **THEN** `ToolCallCard`s for both `grep_file` and `edit_file` appear and reach `done`, and the fixture files end containing `DONE`

#### Scenario: Batch edits array is exercised live
- **WHEN** a single file contains ≥2 distinct TODO comments and the model is instructed to fix them in one `edit_file` call with all replacements in one `edits` array
- **THEN** some `ToolCallActivity` has `input['edits'].length >= 2` and reaches `done`, and the fixture files end with at least one TODO line replaced to read `// DONE` and no line beginning with `// TODO` (line-anchored, per design D4)

#### Scenario: Unique-match handling with self-correction
- **WHEN** a fixture contains two identical match targets and the model is asked to change only one without using `replace_all`
- **THEN** the countA region has a `DONE` comment token and no `TODO` token, the countB region has a `TODO` token and no `DONE` token (comment-token-anchored region assertions), an `edit_file` tool card appears, and the run reports whether a rejection (`error` card) occurred — the rejection is maximized in probability but not deterministically guaranteed

#### Scenario: glob_file invoked live
- **WHEN** the model is asked (through the CLI) to locate files by glob pattern using `glob_file` only
- **THEN** a `glob_file` `ToolCallCard` appears and reaches `done`, and its returned paths are workspace-relative and include the expected fixture files

### Requirement: Live test output observability

真实对话测试 SHALL 直接在原群核对每位相关成员的真实上下文、同次工具调用、输入、返回和投递。无论成功、失败或中断，报告只记原群和相关记录定位、结论与限制。

#### Scenario: 核对调用
- **WHEN** 测试涉及工具调用
- **THEN** 先按群和成员用 `group.view` 查真实上下文，再用 `message.query` 指定 `privateMemberId` 核对调用与返回。工具卡仅用于验证显示

#### Scenario: 失败或超时
- **WHEN** 测试超时、出错或提前结束
- **THEN** 保留原群中的首次失败，按原记录核对最后成功步骤及首个失败步骤。无法归因时说明限制，不改变原有失败或受阻判定

#### Scenario: 文件变更
- **WHEN** 成员使用文件工具写入或修改文件
- **THEN** 将实际调用与各目标文件的最终内容逐一核对，在原处检查结果，禁止抄录工具输入或输出
