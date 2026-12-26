# fake-sidecar

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-fb21a711714c28a1.23408bab97adbea8 Queue chunk event

**Fake sidecar event queuing** · 主规格

- **WHEN** `fake.queueChunk("Hello")` is called before `sendMessage()`
- **THEN** the `onChunk` callback is invoked with "Hello" during `sendMessage()` execution

### S-16fe690e0e27c1c8.85f7934da2aefcab Queue tool call event

**Fake sidecar event queuing** · 主规格

- **WHEN** `fake.queueToolCall('{"name":"read_file","input":{"path":"/f"}}')` is called before `sendMessage()`
- **THEN** the `onToolCall` callback is invoked with the tool call JSON during `sendMessage()` execution

### S-e3fb4e4a300f5ab3.2b175575ff67536d Queue done event

**Fake sidecar event queuing** · 主规格

- **WHEN** `fake.queueDone(code: 0, stopReason: "end_turn")` is called before `sendMessage()`
- **THEN** the `onDone` callback is invoked with `(0, null, "end_turn")` after all previous events

### S-87994cd5016e2b8c.a5c608ca54a47e71 Queue error done event

**Fake sidecar event queuing** · 主规格

- **WHEN** `fake.queueDone(code: 1, error: "API Error")` is called before `sendMessage()`
- **THEN** the `onDone` callback is invoked with `(1, "API Error", null)`

### S-2c01d28a3c3cd70b.71b70929d8b4779a readFile returns controlled result

**Fake sidecar tool execution stubs** · 主规格

- **WHEN** `fake.stubReadFile('{"ok":true,"content":"hello"}')` is set before `sendMessage()`
- **THEN** any call to `fake.readFile(anyPath)` returns `'{"ok":true,"content":"hello"}'`

### S-ed85781851249b96.b21849adc527b1d6 listDir returns controlled result

**Fake sidecar tool execution stubs** · 主规格

- **WHEN** `fake.stubListDir('{"ok":true,"entries":[{"name":"f.txt"}]}')` is set before `sendMessage()`
- **THEN** any call to `fake.listDir(anyPath)` returns the stubbed JSON

### S-b52d350b28b5da6b.8175d9cf389f9e1b Message followed by tool call followed by done

**Fake sidecar multi-event sequence** · 主规格

- **WHEN** events are queued in order: chunk("Thinking..."), toolCall("read_file"), chunk("Result is..."), done(0, "end_turn")
- **THEN** callbacks are invoked in the exact same order during `sendMessage()`

### S-65f7344bd4258528.1c3bf1166515be39 setWorkspace called

**Fake sidecar setWorkspace** · 主规格

- **WHEN** `fake.setWorkspace("/test/path")` is called
- **THEN** the call completes without error and without side effects
