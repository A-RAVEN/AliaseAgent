# live-test-visual-acceptance

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-770adadd37e2471b.2db235d9e32640e6 单用例成功路径截图

**Live test end-of-case screenshot capture** · 主规格

- **WHEN** 一个 live 用例（如 `real_api_test` 3.1）完成真实模型回复并渲染
- **THEN** 测试在 teardown 前把该 旧界面框架 场景捕获为 `test/live_visual/<用例名>.png`
- **AND** 该 PNG 能反映 旧界面框架 场景渲染（回答气泡正确绘制，非黑/空白/裁剪帧）

### S-4b8278978c27781d.21462fc96e6f06c3 用例失败时仍尝试截图

**Live test end-of-case screenshot capture** · 主规格

- **WHEN** 一个 live 用例抛出断言失败、超时、或静默完成（诚实 fail）
- **THEN** 该用例在 `fail()` 抛出前（try/finally 或 pre-fail capture）仍尝试截图
- **AND** 若截图成功则产出 `<用例名>.png`（呈现失败态画面）；若失败则记录日志、不阻断
- **AND** 既有断言与 fail 行为完全不受影响

### S-b719782f334e5dcc.cd6ab42aba7b5d90 截图失败不阻断测试

**Live test end-of-case screenshot capture** · 主规格

- **WHEN** 用例截图时 `toImage` 抛错或写盘失败
- **THEN** 该失败被 try/catch（或等效）吸收并记录日志，**不** `fail` 测试
- **AND** 用例本身原有的断言逻辑不受影响

### S-42a17fe51879c0a6.134514e1df5589e8 截图非空白校验且不留 stale 文件

**Live test end-of-case screenshot capture** · 主规格

- **WHEN** 用例截图写入 `test/live_visual/<用例名>.png`
- **THEN** 该 PNG SHALL 通过非空白/非空校验（字节数/尺寸阈值），否则视为失败
- **AND** 捕获失败时 SHALL **删除**目标文件——不得留下上一轮旧的 `<用例名>.png`（stale）被误读为当前轮

### S-f26cbabba7199567.17c2a63c45940072 输出目录隔离

**Live test end-of-case screenshot capture** · 主规格

- **WHEN** 用例截图写入 `test/live_visual/`
- **THEN** 该目录与 `test/smoke/output/`（FakeSidecar 像素回归基线）隔离
- **AND** `test/live_visual/` SHALL 被 `.gitignore` 忽略，截图不入库

### S-6b256e78dded6d4b.646b3d26d81d9e36 Answer bubble rendered

**Native-vision visual acceptance by main loop** · 主规格

- **WHEN** 主循环读取某用例的截图
- **THEN** 主循环核实存在一个**非流式** assistant MessageBubble、文本长度 **≥ 设定下限**（如 ≥20 字符）、非空白、非 "Error:" 开头——用**结构线索 + 量化阈值**判定，**不比对真实模型的非确定文本**（每次回复文本/长度/工具选择都变，文本匹配不可判）
- **AND** 若气泡缺失/空白/低于阈值/为 Error: 开头，主循环如实报告该图异常而非通过

### S-17a330e5214813b4.b0801c50c97ca6b5 Tool card rendered with result

**Native-vision visual acceptance by main loop** · 主规格

- **WHEN** 用例涉及工具调用且在截图中出现 `ToolCallCard`
- **THEN** 主循环核实工具卡状态为 done 且能看到工具名与结果预览
- **AND** 若工具卡缺失或状态非预期，主循环如实报告

### S-edceec957e2346f3.1af54935412ab736 Layout sanity

**Native-vision visual acceptance by main loop** · 主规格

- **WHEN** 主循环读取截图
- **THEN** 主循环核实布局正常（左侧会话边栏 + 右侧聊天区），无黄黑 overflow 横幅、无裁切、**异常空白/黑块占比低于阈值**（如整图 <30%）、侧边栏宽度在合理区间
- **AND** 若有布局异常，主循环如实报告

### S-7fa7c309d66bf30d.cedeffbdd1e43f42 Acceptance report is honest

**Native-vision visual acceptance by main loop** · 主规格

- **WHEN** 主循环完成对该用例截图的验收
- **THEN** 报告输出该用例的通过/异常/截图无效三态之一，并附具体观察
- **AND** 不得为得出"通过"而依赖未经证实的推测或隐藏异常

### S-14d42e2826bce60b.310e88909cc07915 Spike produces a valid image

**Spike-first validation gate** · 主规格

- **WHEN** 单用例（3.1）结尾运行 Spike 截图
- **THEN** 产出 `test/live_visual/3.1_basic.png` 且主循环能从中读到回答答复内容
- **AND** 该结果为 gating：**Spike 通过 SHALL 先停下向用户报告结果并交回 go/no-go，用户确认"继续"后才**铺满其余用例（非自动继续——Spike 是可行性证明 + 用户确认点，见 design D2 返工 #11）

### S-6dc17308fb1e0899.4330fe2acbc54841 Spike fails and triggers fallback

**Spike-first validation gate** · 主规格

- **WHEN** Spike 截图得到黑帧/空白/`toImage` 抛错，主循环无法从中读出内容
- **THEN** 记录 Spike 失败，**不**铺满其余用例
- **AND** 按 design 决策点切换到 PowerShell `CopyFromScreen` 方案并更新 artifacts

### S-d2793423f4b02d58.948fd7b0898a8a3e 无头核心 live 留页面截图并被读图验收

**无头核心 live 的页面截图视觉证据** · 主规格

- **WHEN** 一个无头核心 live 用例（如浏览器工具多步浏览）驱动真实模型完成浏览
- **THEN** 用例经 `browser.screenshot` 把当前页面截图（JPEG）写入 `test/live_visual/<用例名>.png`（或 .jpg），且主循环实际读图验收（非只看 "All tests passed"）

### S-db7ed4196cc3867a.7de2b489270c3d1b 失败路径也尝试留页面截图

**无头核心 live 的页面截图视觉证据** · 主规格

- **WHEN** 无头核心 live 用例在浏览中途失败（断言失败/超时/模型 API 错误）
- **THEN** 在 fail 抛出前（try/finally 或 pre-fail capture）仍尝试经 `browser.screenshot` 留图；若浏览器会话已死导致截图不可得，记录日志、不阻断，既有断言与 fail 行为不受影响

### S-ca21f8fb4ec0bd4d.15c9f3d9830c5403 页面截图不冒充 旧界面框架 场景截图

**无头核心 live 的页面截图视觉证据** · 主规格

- **WHEN** 核对某份页面截图证据的来源
- **THEN** 它来自 `browser.screenshot` 通道（被浏览页面的 JPEG），MUST NOT 被引用为窗口版 live 的 旧界面框架 场景渲染证据；窗口版用例的既有验收（RepaintBoundary 捕获 + 旧界面框架 场景视觉线索清单）不被本要求替代
