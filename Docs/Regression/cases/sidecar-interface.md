# sidecar-interface

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-635e6176bfbfabee.084e54d744b65d82 SidecarBridge implements ISidecar

**ISidecar interface definition** · 主规格

- **WHEN** `SidecarBridge` is modified to `implements ISidecar`
- **THEN** all existing call sites compile without changes
- **AND** `SidecarBridge` behavior is unchanged

### S-8b1f476d626a9110.cf5a638472c6ff3b FakeSidecar implements ISidecar

**ISidecar interface definition** · 主规格

- **WHEN** `FakeSidecar` is declared as `implements ISidecar`
- **THEN** it satisfies all method signatures required by the interface
- **AND** 旧核心 analyzer confirms no missing overrides

### S-d85577ecaced4c90.3c409c5b59ff9bcc Default behavior unchanged

**ChatScreen accepts injectable ISidecar** · 主规格

- **WHEN** `ChatScreen` is constructed without the `sidecar` parameter
- **THEN** it uses `SidecarBridge.instance` as before
- **AND** all existing functionality works identically

### S-cff7d8c7de8fd008.5122b613bd83e419 Fake sidecar injected

**ChatScreen accepts injectable ISidecar** · 主规格

- **WHEN** `ChatScreen` is constructed with a `FakeSidecar` instance
- **THEN** message sending goes through the fake instead of the real sidecar
- **AND** the `setWorkspace()` call in `initState` is skipped
