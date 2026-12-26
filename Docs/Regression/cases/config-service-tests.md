# config-service-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-b80d3337151f57da.79a8a94e315b1961 Config with one provider and one agent type

**Valid config file** · 主规格

- **WHEN** config.json contains valid JSON with version, one provider (api_key + base_url), and one agent type
- **THEN** ConfigService.load() returns ConfigStatus.ok with an AppConfig containing the provider and agent type

### S-f6c2b48adc08bf86.f97afbb13936ef92 Config with multiple providers

**Valid config file** · 主规格

- **WHEN** config.json contains multiple providers and agent types
- **THEN** all providers and agent types are loaded into the AppConfig

### S-0ec701c13bd988af.54bac6eb4f47a8ca No config file

**Missing config file** · 主规格

- **WHEN** the config file path does not exist
- **THEN** ConfigService.load() returns ConfigStatus.notFound

### S-c8e0faf212d6c428.9c169bb55ba1fff9 Invalid JSON syntax

**Malformed config file** · 主规格

- **WHEN** config.json contains text that is not valid JSON
- **THEN** ConfigService.load() returns ConfigStatus.malformed with error description

### S-26c4c8c969e3b1fd.00c24125a4c6fb83 Missing nested required fields

**Malformed config file** · 主规格

- **WHEN** config.json has valid JSON but a provider entry is missing its `api_key` field (e.g., `{"providers": {"a": {"base_url": "..."}}}`)
- **THEN** ConfigService.load() returns ConfigStatus.malformed with error description

### S-6da6a40515c93f5e.3eb4d061d3de3c40 Injected config path used in tests

**ConfigService supports path injection for testing** · 主规格

- **WHEN** ConfigService.load(configPath: '/tmp/test_config.json') is called
- **THEN** the specified path is used instead of the default configPath
- **AND** when configPath is omitted, the default `ConfigService.configPath` is used (backward compatible)
