# setup-dialog-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-c6f01412d3ece9b4.460bfb69f019ca6a Dialog shows on first launch

**Setup dialog renders** · 主规格

- **WHEN** the app has no config file and shows the SetupDialog
- **THEN** step one displays a provider name field, a base URL field, and a TextField for API key entry
- **AND** after step one submits, step two performs the catalog probe and then displays a model dropdown defaulting to the first catalog entry
- **AND** no context-window input exists anywhere in the wizard
- **AND** a "Start" button completes the wizard only after both steps are valid

### S-176ff8dc135af6b9.0e3d5def25cc4dae Probe failure blocks the wizard

**Setup dialog renders** · 主规格

- **WHEN** step two's probe fails or returns an empty catalog and the user taps Start
- **THEN** the wizard does not complete and names the probe failure; no config is written

### S-796f6f8ea4876fc2.19558e6d8d42b6ef Empty API key blocked

**Setup dialog validates input** · 主规格

- **WHEN** the user taps Start with an empty API key field
- **THEN** the dialog does not dismiss
- **AND** a validation error ("Please enter an API key") is shown

### S-0c2cd25e4dfc0ed0.62487317595c3337 Empty or duplicate provider name blocked

**Setup dialog validates input** · 主规格

- **WHEN** the user submits with an empty provider name, or a name that already exists in `providers`
- **THEN** submission is rejected with the offending field named and all entered values preserved

### S-187d549cbda4c547.f7516d43bfa629e5 Invalid base URL blocked

**Setup dialog validates input** · 主规格

- **WHEN** the user submits a base URL that is not an absolute http(s) URL (e.g. `127.0.0.1:3425` without scheme, or `ftp://x`)
- **THEN** submission is rejected naming the base URL field, and no config is written

### S-1d9223dcf718e62e.04cb048f814073b4 Probe failure or empty catalog blocked

**Setup dialog validates input** · 主规格

- **WHEN** the user taps Start and the provider probe fails or returns an empty model catalog
- **THEN** submission is rejected naming the probe failure, and no config is written

### S-e32e6e9bf08a8269.076fba8fa5434c17 Valid provider and probed catalog submitted

**Setup dialog creates config on valid submit** · 主规格

- **WHEN** user enters a non-empty provider name, a valid base URL, an API key, and the probe succeeds with a non-empty catalog, then taps Start
- **THEN** the onComplete callback is invoked
- **AND** ConfigService.save() is called with a config containing `providers.<name>` (entered key, normalized base URL, persisted `models` list and `discovered_at`) and `general.model` equal to the catalog's first entry, and no `max_context_tokens` key under `general`

### S-6c5c9896f3f288a8.f330bdc30effeaef Cannot dismiss by tapping outside

**Setup dialog is non-dismissible** · 主规格

- **WHEN** the setup dialog is displayed via showDialog with barrierDismissible: false
- **THEN** tapping outside the dialog does not close it
