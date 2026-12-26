# extended-thinking

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-b28c859d34e698fa.52ff2274ca2e093c Thinking enabled with effort level

**Extended thinking enablement via adaptive API** · 主规格

- **WHEN** `send_message` is called with `thinking_mode = "adaptive"` and `thinking_effort = "high"`
- **THEN** the request body includes `"thinking":{"type":"adaptive","display":"summarized"}`, `"output_config":{"effort":"high"}` and uses the independently resolved output budget

### S-e443cab1cd4e61c3.4b4ee1aaf82160fa Thinking disabled (absent config)

**Extended thinking enablement via adaptive API** · 主规格

- **WHEN** the resolved profile has no valid thinking effort
- **THEN** the request body includes `thinking.type=disabled` without output_config and uses the independently resolved output budget

### S-8ee465435930edd9.02d3eaf29a41296d Thinking disabled (unrecognized effort)

**Extended thinking enablement via adaptive API** · 主规格

- **WHEN** an agent type config has an unrecognized `thinking_effort` value
- **THEN** the system treats it as disabled

### S-91f49405fd9a4f75.ee6a5fe0f00a0631 Display summarized ensures visible thinking

**Thinking display configuration** · 主规格

- **WHEN** the API request includes thinking configuration
- **THEN** `"display":"summarized"` is always set alongside `"type":"adaptive"`

### S-557470ecad99fe99.41c4e9e953901e63 Thinking card appears on block completion

**Thinking block UI rendering** · 主规格

- **WHEN** the `on_thinking` callback fires with a complete thinking block
- **THEN** a `ChatThinkingItem` is created and a `ThinkingCard` widget appears in the chat area, default collapsed with a character count summary in the header

### S-9edb39aa4417fe3f.8c5ff847aef82169 Multiple thinking blocks per turn

**Thinking block UI rendering** · 主规格

- **WHEN** the model produces thinking blocks interleaved with tool calls (e.g., thinking → tool_use → thinking → text)
- **THEN** each thinking block appears as a separate `ThinkingCard` at its chronological position in the chat list

### S-29d8aadd852e1709.0b5d0f2275296305 Click to expand

**Thinking card expand/collapse interaction** · 主规格

- **WHEN** user clicks the header of a collapsed thinking card
- **THEN** the card expands to show the full thinking content

### S-b916ab2dabcdc58f.657f36067989af69 Click to collapse

**Thinking card expand/collapse interaction** · 主规格

- **WHEN** user clicks the header of an expanded thinking card
- **THEN** the card collapses to show only the header

### S-c038bbd22caae3a2.4bb1e5dc132462e0 Thinking card header updates on completion

**Thinking card expand/collapse interaction** · 主规格

- **WHEN** all thinking content has been received and the turn completes
- **THEN** the header switches from animated dots to "· N chars" character count; the expand/collapse state is unchanged

### S-a0bc00ee7afac77f.c931e4a21693f710 Malformed thinking JSON

**Thinking parse failure handling** · 主规格

- **WHEN** `on_thinking` receives data that fails `jsonDecode`
- **THEN** the error is logged via `debugPrint`, no `ChatThinkingItem` is created, and the stream continues to completion

### S-ac82a047d4147ee4.3d9de6b19b57e854 Thinking blocks saved with message

**Thinking persistence in database** · 主规格

- **WHEN** an assistant turn includes one or more thinking blocks
- **THEN** the message row's `thinking_json` column contains a JSON array like `[{"type":"thinking","thinking":"...","signature":"..."}, ...]`

### S-132da2fe17de12ea.a025eaec3d889448 Thinking blocks loaded from database

**Thinking persistence in database** · 主规格

- **WHEN** a conversation with thinking blocks is reloaded from the database
- **THEN** the thinking blocks are reconstructed into `ChatThinkingItem` widgets in the correct chronological order, prepended before tool call cards and message text

### S-26a5ac81a79b6bca.d8f0716d659919c6 No thinking in message

**Thinking persistence in database** · 主规格

- **WHEN** an assistant turn has no thinking blocks
- **THEN** the `thinking_json` column is NULL

### S-7296245f06c3355f.159174ecd4f8ca82 Thinking blocks reconstructed in API messages

**Thinking blocks in API context reconstruction** · 主规格

- **WHEN** `_buildApiMessages` processes an assistant message with `thinking_json = [{"type":"thinking","thinking":"...","signature":"sig123"}]`
- **THEN** the content array starts with `[{"type":"thinking","thinking":"...","signature":"sig123"}, {"type":"text","text":"..."}]`

### S-d5df45f305324884.d001df3ae3d183c6 No thinking blocks in reconstruction

**Thinking blocks in API context reconstruction** · 主规格

- **WHEN** `_buildApiMessages` processes an assistant message with NULL `thinking_json`
- **THEN** the content array starts with `[{"type":"text","text":"..."}]` as before

### S-dc57d70ddef9fc99.2e5a773d41345413 Malformed thinking_json in reconstruction

**Thinking blocks in API context reconstruction** · 主规格

- **WHEN** `_buildApiMessages` encounters a message with invalid JSON in `thinking_json`
- **THEN** the error is logged and thinking blocks are skipped, but the text and tool_use content is still reconstructed normally

### S-87770c5f22c26b84.8096e242985eade8 Delta events carry index

**Thinking block index in events** · 主规格

- **WHEN** a `thinking_delta` SSE event has index 0
- **THEN** the corresponding `on_thinking` payload contains `"index":0`

### S-f528de9ccdbdf6b0.afb2820ad80f4ec8 Final block carries index

**Thinking block index in events** · 主规格

- **WHEN** a thinking block with index 0 reaches content_block_stop
- **THEN** the final `on_thinking` payload contains `"index":0`

### S-32ffe87852fd5d2a.8490a6436df8f776 Deltas not persisted

**Persistence contains final blocks only** · 主规格

- **WHEN** a turn streams N `thinking_delta` events and 1 final `thinking` event for a block
- **THEN** `thinking_json` contains only the final block (1 entry, complete text + signature), not the N delta fragments

### S-0e546ce17313308f.6b3c697b47252027 API context reconstruction stays valid

**Persistence contains final blocks only** · 主规格

- **WHEN** a multi-turn tool loop reconstructs the assistant message from `thinking_json`
- **THEN** every persisted block is a valid `type:"thinking"` content block (never `type:"thinking_delta"`)

### S-ef62b8186f1ca3e3.1568f80e6fa2c41b History rebuild assigns derived indexes

**Rebuilt cards derive index from array order** · 主规格

- **WHEN** a session with 2 persisted thinking blocks (no index field) is reloaded
- **THEN** the rebuilt ChatThinkingItems have indexes 0 and 1 in array order

### S-259557ee7af02bb3.67f27e5a6f80fb73 Turn completion preserves index on instance rebuild

**Rebuilt cards derive index from array order** · 主规格

- **WHEN** the streaming→completed transition rebuilds ChatThinkingItem instances (isStreaming false)
- **THEN** the rebuilt instances keep the same derived indexes as their streaming counterparts
