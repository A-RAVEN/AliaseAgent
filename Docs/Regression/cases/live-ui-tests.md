# live-ui-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-6c8b6851a89747db.68d7e65ab6302ea6 Application exposes the final assistant reply

**Basic conversation via UI** · 主规格

- **WHEN** the app stores an assistant message that is the FINAL reply of a turn (the turn concludes with no further tool calls)
- **THEN** that message SHALL be marked as the final reply (e.g. an `isFinalReply` flag on the ChatMessageItem), and the app SHALL expose the MOST RECENT (last-marked) final reply (e.g. a read-only `finalAssistantReply` accessor returning the last `isFinalReply`-marked message) so the test can read it from state — while an assistant message emitted during an intermediate tool round SHALL NOT be marked/exposed as final

### S-61d23683f0f58f89.ccf5657a3cddc39d User sends message and gets completed AI reply

**Basic conversation via UI** · 主规格

- **WHEN** the test enters a message into the TextField and taps the Send button
- **THEN** within 150 seconds, the app-exposed final assistant reply (`finalAssistantReply`) SHALL be non-empty, non-"Error:" — the test SHALL read it from the app STATE (via the exposed accessor), NOT from whether a MessageBubble is present in the widget tree, so a reply that the app has produced is reliably detected regardless of lazy-list build/recycle timing

### S-951207c2129ad8b4.1d12a28da6026663 Reply detection reads state, not widget rendering

**Basic conversation via UI** · 主规格

- **WHEN** the app has produced (and stored) a non-empty final assistant reply but its MessageBubble has not yet been built (ListView.builder lazy-build) / has been recycled / is off-viewport
- **THEN** the test SHALL still treat the reply as present — it SHALL read the app-exposed `finalAssistantReply` from state, which is independent of widget rendering — and SHALL NOT fail. An intermediate tool-turn text bubble (marked NOT final) SHALL NOT be exposed as the final reply and SHALL NOT be mistaken for one.

### S-703308fab300348c.82ad2449c320215d Streaming completion detection

**Basic conversation via UI** · 主规格

- **WHEN** the AI is streaming a response (isStreaming == true)
- **THEN** the test SHALL NOT treat a not-yet-completed reply as complete; it SHALL wait until the reply completes

### S-26db81a15909155f.a039caec45dfb353 Streaming animation does not block test

**Basic conversation via UI** · 主规格

- **WHEN** the StreamingDots animation is active
- **THEN** the test SHALL use manual pump loops (not pumpAndSettle) and SHALL NOT hang

### S-2a8696875f5835eb.991f7a1bcd92a3d4 AI triggers web_fetch and responds

**Tool call via UI conversation** · 主规格

- **WHEN** search providers are configured AND the test enters an explicit web_fetch request and taps Send
- **THEN** within 150 seconds, a ToolCallCard SHALL appear with toolName "web_fetch"
- **AND** the ToolCallCard status SHALL transition to "Done"
- **AND** the app-exposed final assistant reply (`finalAssistantReply`) SHALL be non-empty — the test SHALL read it from the app STATE (via the exposed accessor), consistent with the "Basic conversation" reply-detection scenarios, independent of widget build/recycle

### S-b35f0ecbb9fd1efa.ddc38c9f44469d1a No search providers configured

**Tool call via UI conversation** · 主规格

- **WHEN** no search providers are configured in config.json
- **THEN** the web_fetch test scenario SHALL be skipped (web_fetch tool is not registered without providers)

### S-e286a2ced95f0503.bd4aff32d0e12a4d API key invalid or network unavailable

**Error classification and resilience** · 主规格

- **WHEN** the app-exposed final assistant reply (`finalAssistantReply`) starts with "Error:" (an external-failure insert)
- **THEN** the test SHALL be marked as skipped via markTestSkipped with the error category and a reference to the original record — it SHALL NOT be classified as an internal-bug silent-completion fail, because an "Error:" reply is distinguishable from a genuinely-empty reply/internal exception

### S-0d07f6c65c6e3ea0.1b34918dafb66e9a Internal bug detected

**Error classification and resilience** · 主规格

- **WHEN** a ToolCallCard shows status "Error", or the assistant reply is non-empty without "Error:" prefix but tool call failed
- **THEN** the test SHALL fail with an assertion error
- **NOTE** an internal error surfaced via `_storeError` becomes an "Error:"-prefixed reply and is classified by the "API key invalid / network unavailable" skip scenario (pre-existing behavior, unchanged by this change) — making internal-vs-external error classification (so every internal bug fails rather than skips) is OUT OF SCOPE for this change

### S-708bd8f03cc42149.e55878f2f2d07734 Test timeout

**Error classification and resilience** · 主规格

- **WHEN** no completed assistant reply is detected within 150 seconds AND (the conversation is still streaming (ChatArea.isStreaming == true) OR streaming was never observed during the wait — e.g. a hang in the pre-stream DB preamble that never reaches isStreaming == true)
- **THEN** the test SHALL fail with a TimeoutException (indicates an internal bug such as pipe deadlock or a pre-stream hang)

### S-bdb343e1b202dc60.49011db1759f697b Silent completion (no reply read from state)

**Error classification and resilience** · 主规格

- **WHEN** the conversation stops streaming (ChatArea.isStreaming == false) AND, after a bounded grace period (e.g. 500 ms — on the error path `_endStreaming` sets isStreaming=false BEFORE `await _storeError` inserts the Error reply, so `finalAssistantReply` is briefly null before that insert completes), the app-exposed final assistant reply (`finalAssistantReply`) is still absent/null AND is not an "Error:"-prefixed insert — either the model returned an empty final text (e.g. a thinking-only response under adaptive thinking) or an internal exception ended the turn (e.g. a failing message/DB insert or sidecar error), which the test cannot distinguish
- **THEN** the test SHALL fail with a clear attributable message naming the ambiguity ("model empty reply or internal exception"), with a reference to the existing record and the file verification outcome — it SHALL NOT be skipped, because skipping would silently mask internal bugs and contradict the "Internal bugs SHALL fail" requirement
- **AND** the test SHALL read `finalAssistantReply` from the app STATE (not a one-shot widget scan), so that a reply which the app produced (and stored) but whose bubble was momentarily unbuilt is NOT misjudged as a silent completion; and an intermediate tool-turn text bubble (marked NOT final) SHALL NOT be exposed as the final reply
- **SCOPE** an "Error:"-prefixed final reply (whether an external API failure OR an internal error surfaced via `_storeError`) is classified by the "API key invalid / network unavailable" skip scenario, NOT by this silent-completion fail — distinguishing internal-vs-external errors is a separate (pre-existing) concern, out of scope for this change

### S-b316750755258f92.b92e9fad74a5d0fc Live test skip does not block other tests

**Error classification and resilience** · 主规格

- **WHEN** all live UI test scenarios are skipped due to API unavailability
- **THEN** unit tests, widget tests, real sidecar tests, and smoke tests SHALL still run independently

### S-11a984b0a67634bf.462f65b1e86a5fdc Test sessions do not pollute user data

**Test data isolation** · 主规格

- **WHEN** 真实测试需要新的会话
- **THEN** 仅在开发版中创建可辨认的测试群，不改动用户原有会话

### S-64d0b5bb692937d9.49fc0ab1fb92f1c4 Cleanup after test

**Test data isolation** · 主规格

- **WHEN** 测试结束、失败、中断或跳过
- **THEN** 仅清理本组运行资源，所有原群和调用记录保留在开发版

### S-c7d1c74b02bdca47.4a04df10557d2401 Config exists

**AppShell-based test setup** · 主规格

- **WHEN** ~/.aliasagent/config.json exists with valid API key and search providers
- **THEN** AppShell SHALL initialize normally, tools SHALL be registered, and the test SHALL proceed

### S-e27a259e534338d4.45cd9a3b5e74e659 Config missing

**AppShell-based test setup** · 主规格

- **WHEN** ~/.aliasagent/config.json does not exist
- **THEN** the test SHALL be skipped (SetupDialog would block the test)

### S-a4650a50c9d4d72b.7b782c3c0a5ad33e 核对调用

**Live test output observability** · 主规格

- **WHEN** 测试涉及工具调用
- **THEN** 先按群和成员用 `group.view` 查真实上下文，再用 `message.query` 指定 `privateMemberId` 核对调用与返回。工具卡仅用于验证显示

### S-f7096c929385b72d.5e5da48df271793c 失败或超时

**Live test output observability** · 主规格

- **WHEN** 测试超时、出错或提前结束
- **THEN** 保留原群中的首次失败，按原记录核对最后成功步骤及首个失败步骤。无法归因时说明限制，不改变原有失败或受阻判定

### S-1abdd189a39c975c.9448923350f3cbd0 文件变更

**Live test output observability** · 主规格

- **WHEN** 成员使用文件工具写入或修改文件
- **THEN** 将实际调用与各目标文件的最终内容逐一核对，在原处检查结果，禁止抄录工具输入或输出

### S-6e2be100c991fba9.39702ae0aec4fcda 无工具调用

**Live test output observability** · 主规格

- **WHEN** 需要判断该轮是否调用了工具
- **THEN** 仅在相关成员原有上下文和记录足以覆盖该轮时确认未调用。缺少工具卡或记录不完整不能证明没有调用
