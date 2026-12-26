# visual-regression

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-9f333916b51281d2.264c0df89f1ad654 Screenshot after empty state render

**Automated screenshot capture in test scenarios** · 主规格

- **WHEN** integration test renders ChatScreen in empty state
- **AND** `RepaintBoundary.toImage()` captures the widget tree as a PNG
- **THEN** a PNG screenshot is saved to `test/smoke/output/empty_state.png`
- **AND** the file size is non-zero

### S-b31df19db14bb30f.1b6e5c9f6565be8e Screenshot after auto-title update

**Automated screenshot capture in test scenarios** · 主规格

- **WHEN** integration test triggers auto-title update
- **THEN** a PNG screenshot is saved to `test/smoke/output/auto_title.png`

### S-bce9178f2b918222.5a6072d0030ddfc8 Screenshot after tool call renders

**Automated screenshot capture in test scenarios** · 主规格

- **WHEN** integration test triggers a tool call event
- **THEN** a PNG screenshot is saved to `test/smoke/output/tool_card.png`

### S-df297c49ac7b6b56.0a5c17a21158c69e Screenshot after error renders

**Automated screenshot capture in test scenarios** · 主规格

- **WHEN** integration test triggers an error event
- **THEN** a PNG screenshot is saved to `test/smoke/output/error.png`

### S-e628ebcfb60bd591.9c492b1cac2444f3 No reference screenshots exist

**Baseline generation on first run** · 主规格

- **WHEN** `test/smoke/references/` is empty
- **AND** screenshots are captured to `test/smoke/output/`
- **THEN** the screenshots are copied to `test/smoke/references/` as baseline
- **AND** the step reports "BASELINE_CREATED" instead of pass/fail

### S-30ec707dc128f24a.60ea62cd0ac4d2a9 Screenshot matches baseline

**Visual regression on subsequent runs** · 主规格

- **WHEN** a captured screenshot has the same SHA256 hash as its reference
- **THEN** the visual check passes

### S-d9aca4a8cd6593ad.e5a85c6124265eb1 Screenshot differs from baseline

**Visual regression on subsequent runs** · 主规格

- **WHEN** a captured screenshot has a different SHA256 hash from its reference
- **THEN** the difference is reported with the affected screenshot name
- **AND** the step fails

### S-0c5dedc27aaeae84.0f8ee70427136c6a run_all.sh includes visual regression

**Integration with unified smoke test runner** · 主规格

- **WHEN** `bash test/smoke/run_all.sh` is executed
- **THEN** after step 4 (launch & verify), step 5 runs integration tests with visual capture
- **AND** the final report includes visual regression pass/fail status
