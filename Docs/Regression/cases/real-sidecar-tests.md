# real-sidecar-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-4c8980e7404a4b78.815ee42d6d838ae6 同一进程恢复上下文不重复初始化

**真实动态库测试使用上下文夹具** · 主规格

- **WHEN** 测试用同一句柄连续调用两次 `create_context`
- **THEN** 第二次返回 `created:false`，且第一次设置的工作区与文件版本记录仍然保留

### S-f2e92c19abd157d0.bb7408d65bc25983 机器级接口先于任何上下文也能调用

**真实动态库测试使用上下文夹具** · 主规格

- **WHEN** 测试进程尚未创建任何上下文时调用 `ping` 或 `ensure_search_infra("{}")`
- **THEN** 调用 SHALL 按其既有契约返回，SHALL NOT 报 `unknown_context`

### S-884e0777769bc28c.78ebf3fde82423a0 ping returns pong

**ping FFI call returns pong** · 主规格

- **WHEN** `ping` is called via FFI
- **THEN** the function returns the string "pong"

### S-b9f391a640f56ee3.c52cf7236c7a8d2a set valid workspace directory

**set_workspace FFI call succeeds** · 主规格

- **WHEN** `set_workspace` is called with a valid directory path
- **THEN** the function returns without crash and the return value is a non-null string

### S-d50cffee519a50e2.9f49408fee87bb2f read existing text file

**read_file FFI call returns correct content** · 主规格

- **WHEN** `read_file` is called with the path to `rust/core-host/Cargo.toml`
- **THEN** the return JSON contains `"ok":true` and content contains the string "aliasagent-core"

### S-cdafaa15435f9351.3512ca92554e7ce2 list project test directory

**list_dir FFI call returns JSON array** · 主规格

- **WHEN** `list_dir` is called with the path to `test/unit/`
- **THEN** the return JSON contains `"ok":true` and content is a valid JSON array containing `sidecar_bridge_test`

### S-45691ae9d44c4ba1.a1b30d226598a729 empty config returns ok

**ensure_search_infra returns ok without hanging** · 主规格

- **WHEN** `ensure_search_infra` is called with empty config `"{}"`
- **THEN** the function returns within 5 seconds and the response JSON contains `"ok":true`

### S-c0bd93bc49696fea.d41a799527d41145 get providers after init

**get_search_providers returns valid JSON** · 主规格

- **WHEN** `get_search_providers` is called after `ensure_search_infra("{}")`
- **THEN** the function returns a valid JSON array (may be empty if no providers configured)

### S-a75b46b122cea6f1.22dc19a9f34457ad DLL loads successfully

**sidecar DLL loads without missing dependencies** · 主规格

- **WHEN** `DynamicLibrary.open` is called with the path to `sidecar.dll`
- **THEN** no `ArgumentError` is thrown, indicating all DLL dependencies are resolved, and `read_file` symbol can be looked up

### S-3bc8f6e1ca159fc7.77ded14144d8cc81 Literal private IPv4 blocked

**web_fetch SSRF pre-spawn check blocks internal IPs** · 主规格

- **WHEN** `web_fetch` is called with `{"url":"http://192.168.1.1/"}`
- **THEN** the function returns `{"ok":false}` with an error containing "internal address" or "not allowed", without spawning a subprocess or making a network request

### S-be87dac1a4211f2d.16341c52ab164f8f Loopback blocked

**web_fetch SSRF pre-spawn check blocks internal IPs** · 主规格

- **WHEN** `web_fetch` is called with `{"url":"http://127.0.0.1:8080/"}`
- **THEN** the function returns an SSRF error

### S-d6a27a0ffa1e2bc8.9c439aee33bc3e86 file:// scheme blocked

**web_fetch SSRF pre-spawn check blocks internal IPs** · 主规格

- **WHEN** `web_fetch` is called with `{"url":"file:///etc/passwd"}`
- **THEN** the function returns a scheme error containing "not allowed"

### S-567520d97f19680d.dc1cc710d77d554f localhost hostname blocked

**web_fetch SSRF pre-spawn check blocks internal IPs** · 主规格

- **WHEN** `web_fetch` is called with `{"url":"http://localhost/admin"}`
- **THEN** the function returns an SSRF error containing "internal address"

### S-7d8d663d27aa51f3.88eead356bed5db4 read_file after set_workspace

**read_file requires set_workspace first** · 主规格

- **WHEN** a context is created, `set_workspace` is called with the project root on that context, then `read_file` is called with `rust/core-host/Cargo.toml` on the same context
- **THEN** the file content is returned successfully

### S-c6a037f505265674.e064901c99693bbf Another context is not implicitly initialized

**read_file requires set_workspace first** · 主规格

- **WHEN** context 甲 has a workspace but context 乙 was only created and never initialized
- **THEN** `read_file` on 乙 SHALL NOT resolve paths using 甲's workspace; it SHALL report that 乙's workspace is unset

### S-13ae0a8fdb0659b6.2cf1b14861c4ee61 Window-based live run is visible

**Live tests are window-based integration tests (规范形态)** · 主规格

- **WHEN** the window-based live suite is run on a desktop device
- **THEN** the full app renders in a real window and the model's streaming reply / tool cards are visible on screen

### S-23b7d08322582412.a1c9e5aa5f44b5a3 Default run excludes live tests

**Live tests are window-based integration tests (规范形态)** · 主规格

- **WHEN** the test suite runs without the live flag
- **THEN** `live`-tagged tests are reported as skipped with the configured reason

### S-26af9064557deb26.b4b7ca8eb98d3289 Missing config skips gracefully

**Live tests are window-based integration tests (规范形态)** · 主规格

- **WHEN** the live suite runs without a complete config (api_key, base_url, or model missing) or the API is unavailable
- **THEN** the suite skips with a clear reason rather than failing or firing calls against a wrong default endpoint

### S-6fcc575704cb4955.abadacc18a89f14d Natural multi-tool completion

**Live tests cover file search/edit tools end-to-end in the window** · 主规格

- **WHEN** the model is asked (through the CLI) to find and replace all TODO comments using the file tools
- **THEN** `ToolCallCard`s for both `grep_file` and `edit_file` appear and reach `done`, and the fixture files end containing `DONE`

### S-869d4ee26e1f25fa.27e7ee34151a2cb9 Batch edits array is exercised live

**Live tests cover file search/edit tools end-to-end in the window** · 主规格

- **WHEN** a single file contains ≥2 distinct TODO comments and the model is instructed to fix them in one `edit_file` call with all replacements in one `edits` array
- **THEN** some `ToolCallActivity` has `input['edits'].length >= 2` and reaches `done`, and the fixture files end with at least one TODO line replaced to read `// DONE` and no line beginning with `// TODO` (line-anchored, per design D4)

### S-620f471399fa4fe2.40be8095ca891486 Unique-match handling with self-correction

**Live tests cover file search/edit tools end-to-end in the window** · 主规格

- **WHEN** a fixture contains two identical match targets and the model is asked to change only one without using `replace_all`
- **THEN** the countA region has a `DONE` comment token and no `TODO` token, the countB region has a `TODO` token and no `DONE` token (comment-token-anchored region assertions), an `edit_file` tool card appears, and the run reports whether a rejection (`error` card) occurred — the rejection is maximized in probability but not deterministically guaranteed

### S-9bec4027344d6b91.df253ed296fb2b11 glob_file invoked live

**Live tests cover file search/edit tools end-to-end in the window** · 主规格

- **WHEN** the model is asked (through the CLI) to locate files by glob pattern using `glob_file` only
- **THEN** a `glob_file` `ToolCallCard` appears and reaches `done`, and its returned paths are workspace-relative and include the expected fixture files

### S-0e49fb0d37e7d3e3.7b782c3c0a5ad33e 核对调用

**Live test output observability** · 主规格

- **WHEN** 测试涉及工具调用
- **THEN** 先按群和成员用 `group.view` 查真实上下文，再用 `message.query` 指定 `privateMemberId` 核对调用与返回。工具卡仅用于验证显示

### S-8d1546290d70564d.5e5da48df271793c 失败或超时

**Live test output observability** · 主规格

- **WHEN** 测试超时、出错或提前结束
- **THEN** 保留原群中的首次失败，按原记录核对最后成功步骤及首个失败步骤。无法归因时说明限制，不改变原有失败或受阻判定

### S-dc5409b5f6b98039.9448923350f3cbd0 文件变更

**Live test output observability** · 主规格

- **WHEN** 成员使用文件工具写入或修改文件
- **THEN** 将实际调用与各目标文件的最终内容逐一核对，在原处检查结果，禁止抄录工具输入或输出
