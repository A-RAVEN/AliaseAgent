# app-shell-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-529456434005f341.e3ba92edfe8e2733 Loading spinner on startup

**AppShell shows loading state** · 主规格

- **WHEN** the app starts and config loading is in progress (first frame, before configLoader result)
- **THEN** a CircularProgressIndicator is displayed

### S-4f4660a77ce9288d.672a07530666db7d Malformed config error display

**AppShell shows config error** · 主规格

- **WHEN** ConfigService.load() returns ConfigStatus.malformed
- **THEN** an error message is displayed in the app body (Scaffold with AppBar "Configuration Error")

### S-8ea1155c006eca5c.a8a8a5fb62fbe8e5 No config triggers setup

**AppShell triggers setup on missing config** · 主规格

- **WHEN** ConfigService.load() returns ConfigStatus.notFound
- **THEN** the SetupDialog is displayed via showDialog (after the postFrameCallback fires — requires second pump() in tests)

### S-43279efbed1abfba.da84fb74aac81003 Injected config loader used

**AppShell supports DI for testing** · 主规格

- **WHEN** AppShell is constructed with an optional `ConfigResult Function()? configLoader` parameter
- **THEN** that loader is used instead of ConfigService.load()
- **AND** when not provided, defaults to ConfigService.load
