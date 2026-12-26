## Purpose

> **禁止额外采集对话数据。** 涉及真实对话时，只用现有 CLI 逐一核对原群相关成员的「真实上下文」与已有记录。禁止另开监听、轮询抓取、埋点、另存快照、导出正文或复制数据库。截图只验界面，禁止只凭前端消息或截图判断对话过程。

验证真实窗口中的对话与工具调用，从应用状态识别已完成的助手回复，并区分测试超时、无回复和可跳过的错误。真实验收仅用唯一开发版和原数据根，通过 CLI 操作。下文组件交互与内部状态断言仅作组件回归，不能代替真实对话验收。

## Requirements

### Requirement: Basic conversation via UI
The system SHALL support an integration test that types a message into the chat TextField, taps Send, and verifies a COMPLETED (non-empty, non-"Error:") assistant reply is reliably detected.

#### Scenario: Application exposes the final assistant reply
- **WHEN** the app stores an assistant message that is the FINAL reply of a turn (the turn concludes with no further tool calls)
- **THEN** that message SHALL be marked as the final reply (e.g. an `isFinalReply` flag on the ChatMessageItem), and the app SHALL expose the MOST RECENT (last-marked) final reply (e.g. a read-only `finalAssistantReply` accessor returning the last `isFinalReply`-marked message) so the test can read it from state — while an assistant message emitted during an intermediate tool round SHALL NOT be marked/exposed as final

#### Scenario: User sends message and gets completed AI reply
- **WHEN** the test enters a message into the TextField and taps the Send button
- **THEN** within 150 seconds, the app-exposed final assistant reply (`finalAssistantReply`) SHALL be non-empty, non-"Error:" — the test SHALL read it from the app STATE (via the exposed accessor), NOT from whether a MessageBubble is present in the widget tree, so a reply that the app has produced is reliably detected regardless of lazy-list build/recycle timing

#### Scenario: Reply detection reads state, not widget rendering
- **WHEN** the app has produced (and stored) a non-empty final assistant reply but its MessageBubble has not yet been built (ListView.builder lazy-build) / has been recycled / is off-viewport
- **THEN** the test SHALL still treat the reply as present — it SHALL read the app-exposed `finalAssistantReply` from state, which is independent of widget rendering — and SHALL NOT fail. An intermediate tool-turn text bubble (marked NOT final) SHALL NOT be exposed as the final reply and SHALL NOT be mistaken for one.

#### Scenario: Streaming completion detection
- **WHEN** the AI is streaming a response (isStreaming == true)
- **THEN** the test SHALL NOT treat a not-yet-completed reply as complete; it SHALL wait until the reply completes

#### Scenario: Streaming animation does not block test
- **WHEN** the StreamingDots animation is active
- **THEN** the test SHALL use manual pump loops (not pumpAndSettle) and SHALL NOT hang

### Requirement: Tool call via UI conversation
The system SHALL support an integration test that triggers a web_fetch tool call through a natural language message and verifies the tool call card appears and completes. This test SHALL only run when search providers are configured (web_fetch tool registration is gated behind hasProviders).

#### Scenario: AI triggers web_fetch and responds
- **WHEN** search providers are configured AND the test enters an explicit web_fetch request and taps Send
- **THEN** within 150 seconds, a ToolCallCard SHALL appear with toolName "web_fetch"
- **AND** the ToolCallCard status SHALL transition to "Done"
- **AND** the app-exposed final assistant reply (`finalAssistantReply`) SHALL be non-empty — the test SHALL read it from the app STATE (via the exposed accessor), consistent with the "Basic conversation" reply-detection scenarios, independent of widget build/recycle

#### Scenario: No search providers configured
- **WHEN** no search providers are configured in config.json
- **THEN** the web_fetch test scenario SHALL be skipped (web_fetch tool is not registered without providers)

### Requirement: Error classification and resilience
External failures (API/network) SHALL cause the test to be skipped, not failed. Internal bugs SHALL cause the test to fail. Live UI tests SHALL NOT block other test suites.

#### Scenario: API key invalid or network unavailable
- **WHEN** the app-exposed final assistant reply (`finalAssistantReply`) starts with "Error:" (an external-failure insert)
- **THEN** the test SHALL be marked as skipped via markTestSkipped with the error category and a reference to the original record — it SHALL NOT be classified as an internal-bug silent-completion fail, because an "Error:" reply is distinguishable from a genuinely-empty reply/internal exception

#### Scenario: Internal bug detected
- **WHEN** a ToolCallCard shows status "Error", or the assistant reply is non-empty without "Error:" prefix but tool call failed
- **THEN** the test SHALL fail with an assertion error
- **NOTE** an internal error surfaced via `_storeError` becomes an "Error:"-prefixed reply and is classified by the "API key invalid / network unavailable" skip scenario (pre-existing behavior, unchanged by this change) — making internal-vs-external error classification (so every internal bug fails rather than skips) is OUT OF SCOPE for this change

#### Scenario: Test timeout
- **WHEN** no completed assistant reply is detected within 150 seconds AND (the conversation is still streaming (ChatArea.isStreaming == true) OR streaming was never observed during the wait — e.g. a hang in the pre-stream DB preamble that never reaches isStreaming == true)
- **THEN** the test SHALL fail with a TimeoutException (indicates an internal bug such as pipe deadlock or a pre-stream hang)

#### Scenario: Silent completion (no reply read from state)
- **WHEN** the conversation stops streaming (ChatArea.isStreaming == false) AND, after a bounded grace period (e.g. 500 ms — on the error path `_endStreaming` sets isStreaming=false BEFORE `await _storeError` inserts the Error reply, so `finalAssistantReply` is briefly null before that insert completes), the app-exposed final assistant reply (`finalAssistantReply`) is still absent/null AND is not an "Error:"-prefixed insert — either the model returned an empty final text (e.g. a thinking-only response under adaptive thinking) or an internal exception ended the turn (e.g. a failing message/DB insert or sidecar error), which the test cannot distinguish
- **THEN** the test SHALL fail with a clear attributable message naming the ambiguity ("model empty reply or internal exception"), with a reference to the existing record and the file verification outcome — it SHALL NOT be skipped, because skipping would silently mask internal bugs and contradict the "Internal bugs SHALL fail" requirement
- **AND** the test SHALL read `finalAssistantReply` from the app STATE (not a one-shot widget scan), so that a reply which the app produced (and stored) but whose bubble was momentarily unbuilt is NOT misjudged as a silent completion; and an intermediate tool-turn text bubble (marked NOT final) SHALL NOT be exposed as the final reply
- **SCOPE** an "Error:"-prefixed final reply (whether an external API failure OR an internal error surfaced via `_storeError`) is classified by the "API key invalid / network unavailable" skip scenario, NOT by this silent-completion fail — distinguishing internal-vs-external errors is a separate (pre-existing) concern, out of scope for this change

#### Scenario: Live test skip does not block other tests
- **WHEN** all live UI test scenarios are skipped due to API unavailability
- **THEN** unit tests, widget tests, real sidecar tests, and smoke tests SHALL still run independently

### Requirement: Test data isolation
真实验收 SHALL 使用唯一开发版的原数据根。不得另建测试副本、复制数据库或在测试结束后删除会话。

#### Scenario: Test sessions do not pollute user data
- **WHEN** 真实测试需要新的会话
- **THEN** 仅在开发版中创建可辨认的测试群，不改动用户原有会话

#### Scenario: Cleanup after test
- **WHEN** 测试结束、失败、中断或跳过
- **THEN** 仅清理本组运行资源，所有原群和调用记录保留在开发版

### Requirement: AppShell-based test setup
Live UI tests SHALL pump the full AppShell widget (not bare ChatScreen with injected sidecar), so that _initSearchAndTools() executes and registers all tool definitions including web_fetch.

#### Scenario: Config exists
- **WHEN** ~/.aliasagent/config.json exists with valid API key and search providers
- **THEN** AppShell SHALL initialize normally, tools SHALL be registered, and the test SHALL proceed

#### Scenario: Config missing
- **WHEN** ~/.aliasagent/config.json does not exist
- **THEN** the test SHALL be skipped (SetupDialog would block the test)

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

#### Scenario: 无工具调用
- **WHEN** 需要判断该轮是否调用了工具
- **THEN** 仅在相关成员原有上下文和记录足以覆盖该轮时确认未调用。缺少工具卡或记录不完整不能证明没有调用
