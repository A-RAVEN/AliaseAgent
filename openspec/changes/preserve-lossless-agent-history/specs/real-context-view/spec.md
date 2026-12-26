## MODIFIED Requirements

### Requirement: Context snapshot capture
The system SHALL preserve every actual request and response in order at the application gateway boundary, including exact serialized bytes, model settings, system, tool definitions and messages. The latest getter SHALL select from durable originals, never reconstruct from chat history.

#### Scenario: Single-turn send captures snapshot
- **WHEN** a turn is sent with no tool calls
- **THEN** `contextSnapshot` is non-null and its `messages` equals the messages array actually handed to the gateway (deep copy, not a live reference)

#### Scenario: Multi-turn tool send captures the grown snapshot
- **WHEN** a turn executes one or more tool calls (the request list grows via the tool loop)
- **THEN** the most recent `contextSnapshot.messages` includes the accumulated assistant(tool_use) and user(tool_result) rounds actually sent on the last request

#### Scenario: No snapshot ever captured shows a placeholder
- **WHEN** the selected session and member have never sent a request and no legacy gap exists
- **THEN** `contextSnapshot` is null and the context view shows a placeholder

#### Scenario: Session switch isolates history
- **WHEN** the user switches to a session that has not sent, but a prior session captured a snapshot
- **THEN** the selected session shows its own empty state and never exposes another session’s snapshot

### Requirement: Context fidelity boundary
The view SHALL distinguish main requests from separately selectable seam, summary and other auxiliary attempts. Show only actual sent input for the selected request. Identify full results, original pages and historical elisions exactly as sent. Never fill them from later records. Expose actual output, interruption, tool and delivery events separately.

#### Scenario: Separates internal folding requests
- **WHEN** a folding turn also fires seam-selector and summarizer gateway calls
- **THEN** the main view shows its actual input only and each auxiliary request is independently readable

#### Scenario: Shows the raw live-sent tool_result body
- **WHEN** the main request includes a complete tool result longer than 8000 UTF-16 units
- **THEN** the view displays the body exactly as sent without inserting a synthetic omission

#### Scenario: Shows an elided replay body honestly
- **WHEN** a replay contains a legacy elision marker, or a live or replayed request carries only a page and a continuation reference
- **THEN** the view preserves the actual transmitted form, including the marker or reference, and identifies the partial body without exposing omitted text

### Requirement: Test observability of the context view
The real context view SHALL be verifiable through authorized in-product reads. Component fixtures may compare synthetic inputs locally. Real acceptance MUST use the original group records, without a second capture, output dump or exported messages.

#### Scenario: Snapshot readable by a widget test
- **WHEN** a component test drives a synthetic send
- **THEN** the test verifies the presented blocks against the synthetic input

#### Scenario: Original history survives restart
- **WHEN** an authorized reader opens a previous request after restart
- **THEN** original bytes remain verifiable through the same application with no model call

### Requirement: What the real context view shows while compaction runs

During compaction the real context view SHALL pin status above the selected request and distinguish previously sent input from upcoming results. Internal attempts remain separately readable. If no request was sent for the selected member, show a placeholder with status. Clear status when compaction ends.

#### Scenario: Compaction running while this view is shown
- **WHEN** a compaction is running and the user is on (or switches to) the real context view
- **THEN** the top of the view shows the compaction status indicator, stating that the content below is the previously sent request and that the compacted result appears on the next send

#### Scenario: In-progress summaries are not shown
- **WHEN** compaction is generating a summary for some span
- **THEN** the view does not show that summary text, and the content below is still the previously sent request

#### Scenario: No snapshot captured yet
- **WHEN** no request has ever been sent for that member and a compaction is running for the first send
- **THEN** the indicator appears together with the existing no-snapshot placeholder

#### Scenario: Indicator clears with compaction
- **WHEN** compaction ends
- **THEN** the indicator disappears from this view as well

## ADDED Requirements

### Requirement: 历史步骤定位

系统 SHALL 从原群现有成员视图选择发送、请求及事件，默认仍为普通聊天。用量、原件缺失、未发送、读取失败、外部执行器不可见内容分别说明。

#### Scenario: 旧群有用量无正文
- **WHEN** 已有请求用量但该次没有可验证的历史输入
- **THEN** 明示对应缺口和可用原件，不展示为没发过言，不用相邻调用、当前工具列表或历史重建替代
