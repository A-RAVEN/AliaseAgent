# thinking-streaming

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-5c54c707055c4aee.4619d05ce95910dd Thinking deltas delivered in real-time

**Real-time thinking delta delivery** · 主规格

- **WHEN** the API streams `content_block_delta` events with `delta.type == "thinking_delta"` for block index 0
- **THEN** each delta triggers an immediate `on_thinking` callback with `type:"thinking_delta"` and the delta text, before curl completes

### S-5f58fbfef3188259.bb1e5c0368bc5169 Final thinking block after deltas

**Real-time thinking delta delivery** · 主规格

- **WHEN** the thinking block reaches `content_block_stop`
- **THEN** `on_thinking` is invoked with `type:"thinking"` containing the complete thinking text (accumulated from deltas by the parser) and signature

### S-b6bff2c2a7700bf9.dc629e03026132d4 Delta ordering preserved

**Real-time thinking delta delivery** · 主规格

- **WHEN** multiple thinking deltas arrive for the same block index
- **THEN** they are delivered in arrival order with consistent index values

### S-33f375ac1f17bae3.d971aabb41d27c55 Text streams while curl is active

**Real-time text delta delivery** · 主规格

- **WHEN** the API streams `text_delta` events
- **THEN** each delta triggers an immediate `on_chunk` callback before curl completes

### S-343e3db97d85d371.e0ecaea615c4245a No use-after-free across threads

**Callback string lifetime safety** · 主规格

- **WHEN** the curl thread invokes callbacks while the main isolate processes them asynchronously
- **THEN** all string pointers remain valid (no crash, no garbage data)

### S-bc5f42e5e9fd23fe.829062f4714ba547 Storage cleared safely

**Callback string lifetime safety** · 主规格

- **WHEN** a new request starts on one context
- **THEN** only that context's pending string storage from its previous request is cleared, and only after that previous done callback was delivered and that previous curl thread terminated (that context's request mutex + 旧核心 per-context serialization gate guarantee both)

### S-b9cffa8cf22214d7.bc5905cb3789ffb6 Another context cannot clear the storage

**Callback string lifetime safety** · 主规格

- **WHEN** context 甲 has callback strings awaiting 旧核心 delivery while context 乙 starts a request
- **THEN** 乙's gateway SHALL NOT clear or reuse 甲's pending string storage

### S-e93c0bfe3c03e3f2.9c92d5ede687614a Card appears on first delta

**Thinking card dynamic rendering** · 主规格

- **WHEN** the first `thinking_delta` for block index N arrives
- **THEN** a ThinkingCard is created for index N showing the partial text

### S-f23a50e300254aef.8aad09a6968d61d6 Card content grows incrementally

**Thinking card dynamic rendering** · 主规格

- **WHEN** subsequent `thinking_delta` events arrive for index N
- **THEN** the existing card's content is appended with each delta

### S-887cdff04a4c59ae.226e201f31e95975 Final block updates card

**Thinking card dynamic rendering** · 主规格

- **WHEN** the final `type:"thinking"` event arrives for index N
- **THEN** the card content is replaced with the complete thinking text and signature stored

### S-66062c28fc682a04.f1856c74cb618051 Collapse state stays user-controlled during streaming

**Thinking card dynamic rendering** · 主规格

- **WHEN** thinking deltas arrive while the card is collapsed
- **THEN** the card remains collapsed (content still accumulates internally), and the program does not change the user's expand/collapse choice
