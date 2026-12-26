# real-context-view

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-c18fcba12c902cc9.3557fbabaf7e1425 Single-turn send captures snapshot

**Context snapshot capture** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a turn is sent with no tool calls
- **THEN** `contextSnapshot` is non-null and its `messages` equals the messages array actually handed to the gateway (deep copy, not a live reference)

### S-531e0851cea735f0.bd89f7dca6dff70e Multi-turn tool send captures the grown snapshot

**Context snapshot capture** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a turn executes one or more tool calls (the request list grows via the tool loop)
- **THEN** the most recent `contextSnapshot.messages` includes the accumulated assistant(tool_use) and user(tool_result) rounds actually sent on the last request

### S-088a4d6f862d8897.b29914894cd5d377 No snapshot ever captured shows a placeholder

**Context snapshot capture** · 主规格

- **WHEN** no send has occurred since the app started (no snapshot captured in any session)
- **THEN** `contextSnapshot` is null and the context view shows a placeholder

### S-088a4d6f862d8897.c24b3bcce2e91e7b No snapshot ever captured shows a placeholder

**Context snapshot capture** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** the selected session and member have never sent a request and no legacy gap exists
- **THEN** `contextSnapshot` is null and the context view shows a placeholder

### S-c4e9242a902a0438.c7ed3e661253d8d2 Session switch retains the last snapshot, labeled

**Context snapshot capture** · 主规格

- **WHEN** the user switches to a session that has not sent, but a prior session captured a snapshot
- **THEN** `contextSnapshot` is not null and holds the prior session's snapshot, labeled with its sessionId (the view shows "snapshot for session=&lt;id&gt;"), rather than a placeholder

### S-c9c1203c52c21df1.f8c50a8a8a6d9285 Toggle switches view

**View mode toggle** · 主规格

- **WHEN** the user activates the toggle
- **THEN** the visible message area switches between the original conversation view and the real context view

### S-c33fe54b9f5617f7.2fce07ec9554452b Default is conversation view

**View mode toggle** · 主规格

- **WHEN** a session is first opened
- **THEN** the conversation view is shown by default

### S-34c529587245b361.4dc656e62be26d5a Renders all block types

**Complete block rendering** · 主规格

- **WHEN** the snapshot contains a message with text, thinking, tool_use, and tool_result blocks
- **THEN** the view renders each as its own distinct element, in the original order

### S-fb9b87c084b23b36.106560930ab541f3 Empty-content assistant shows its tool_use

**Complete block rendering** · 主规格

- **WHEN** a captured assistant message has empty text but owns tool_use blocks
- **THEN** the view renders the tool_use blocks and shows an explicit `(no text)` placeholder for the empty text block, rather than hiding the whole message

### S-4a2c063b9cf9ac1f.7104ba09a2b7498e Merged summary blocks are rendered distinctly

**Complete block rendering** · 主规格

- **WHEN** the compaction projection puts multiple summary text blocks into one role:user message
- **THEN** the view renders each summary block as its own labeled summary region (not merged into one paragraph)

### S-8b601ef0e9b4a4c9.04ca499b47b097e7 Excludes internal folding requests

**Context fidelity boundary** · 主规格

- **WHEN** a folding turn also fires seam-selector and summarizer gateway calls
- **THEN** the context view shows only the main-conversation request's context, and does not surface those internal calls

### S-85679a5f88578ede.c08c8836359aefe4 Shows the raw live-sent tool_result body

**Context fidelity boundary** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** the main request includes a complete tool result longer than 8000 UTF-16 units
- **THEN** the view displays the body exactly as sent without inserting a synthetic omission

### S-f4cd45d0c9d6f8d2.5206cb14116be846 Shows an elided replay body honestly

**Context fidelity boundary** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a replay contains a legacy elision marker, or a live or replayed request carries only a page and a continuation reference
- **THEN** the view preserves the actual transmitted form, including the marker or reference, and identifies the partial body without exposing omitted text

### S-358d2ce34a7937c6.7cbf7f524ea24d61 System prompt and tools are collapsible

**Collapsible sections and raw copy** · 主规格

- **WHEN** the user opens the context view
- **THEN** the system prompt and the tool list are available in collapsible sections

### S-8be9dae06372d6e6.2254c07830625260 Raw JSON is copyable

**Collapsible sections and raw copy** · 主规格

- **WHEN** the user requests it
- **THEN** the view provides a selectable raw JSON rendering of the captured context (system prompt + messages + tools) that can be copied

### S-2ff820a35168c113.c9e939daa2151e79 Snapshot readable by a widget test

**Test observability of the context view** · 主规格

- **WHEN** a widget test drives a send with a fake sidecar
- **THEN** the test reads `ChatScreenState.contextSnapshot` and the captured messages match what was actually sent

### S-2ff820a35168c113.2e2a96aa3e5ab907 Snapshot readable by a widget test

**Test observability of the context view** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** a component test drives a synthetic send
- **THEN** the test verifies the presented blocks against the synthetic input

### S-2d8c5f6c031d0943.c373353dd07521e9 Headless channel reports the sent projection

**Test observability of the context view** · 主规格

- **WHEN** a compaction projection is sent
- **THEN** `FakeSidecar.lastMessagesJson` reflects the same projection the snapshot captured, before any assert

### S-d0da91f102d914b3.ba775c853b96eec7 Compaction running while this view is shown

**What the real context view shows while compaction runs** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** a compaction is running and the user is on (or switches to) the real context view
- **THEN** the top of the view shows the compaction status indicator, stating that the content below is the previously sent request and that the compacted result appears on the next send

### S-193cbc054c1bffbe.9f8ffa40b73728e3 In-progress summaries are not shown

**What the real context view shows while compaction runs** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** compaction is generating a summary for some span
- **THEN** the view does not show that summary text, and the content below is still the previously sent request

### S-0ec3bf6949285456.8f9f89788f615f0c No snapshot captured yet

**What the real context view shows while compaction runs** · 主规格

- **WHEN** no request has been sent since the app started, and a compaction is running for the first send
- **THEN** the indicator appears together with the existing no-snapshot placeholder

### S-0ec3bf6949285456.a151509632dcb74b No snapshot captured yet

**What the real context view shows while compaction runs** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** no request has ever been sent for that member and a compaction is running for the first send
- **THEN** the indicator appears together with the existing no-snapshot placeholder

### S-b789bd96af880dc2.f63652e0847587a0 Indicator clears with compaction

**What the real context view shows while compaction runs** · 主规格 / preserve-lossless-agent-history (MODIFIED)

- **WHEN** compaction ends
- **THEN** the indicator disappears from this view as well

### S-75b8cddaac00562a.cbb65759e0b3b1ee Session switch isolates history

**Context snapshot capture** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** the user switches to a session that has not sent, but a prior session captured a snapshot
- **THEN** the selected session shows its own empty state and never exposes another session’s snapshot

### S-0fa703b1b71e7a84.6791330616ff4133 Separates internal folding requests

**Context fidelity boundary** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** a folding turn also fires seam-selector and summarizer gateway calls
- **THEN** the main view shows its actual input only and each auxiliary request is independently readable

### S-da7aa8c3bdbc6a0f.34794c5cdeb9e7e1 Original history survives restart

**Test observability of the context view** · preserve-lossless-agent-history (MODIFIED)

- **WHEN** an authorized reader opens a previous request after restart
- **THEN** original bytes remain verifiable through the same application with no model call

### S-f1e52728b6f67863.cf00b3cb9ab5746d 旧群有用量无正文

**历史步骤定位** · preserve-lossless-agent-history (ADDED)

- **WHEN** 已有请求用量但该次没有可验证的历史输入
- **THEN** 明示对应缺口和可用原件，不展示为没发过言，不用相邻调用、当前工具列表或历史重建替代
