## ADDED Requirements

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

### Requirement: 无头核心 live 的页面截图视觉证据

无头核心 live 用例（真实模型经 `agent.send` RPC 驱动真 sidecar，无 旧桌面窗口、无 `-d windows`）SHALL 留下可目视的页面证据：通过本 change 新增的 `browser.screenshot` 通道把被浏览页面的截图（JPEG）存入 `test/live_visual/`，主循环以读图方式验收（read_image 支持 JPEG）。该证据是**被浏览页面的截图**，MUST NOT 冒充窗口版 live 的 旧界面框架 场景截图——本规范既有的窗口版条款（`RepaintBoundary.toImage()` 捕获 旧界面框架 场景、`-d windows`）不变、继续管辖窗口版用例；本要求是无头核心形态的对应物。页面截图的可观测增强定位与窗口版一致：截图失败 SHALL 记录日志但不得使测试失败；失败/通过路径都应尝试留图；捕获失败时 SHALL 删除目标文件，不留旧图被误读为当前轮。

#### Scenario: 无头核心 live 留页面截图并被读图验收

- **WHEN** 一个无头核心 live 用例（如浏览器工具多步浏览）驱动真实模型完成浏览
- **THEN** 用例经 `browser.screenshot` 把当前页面截图（JPEG）写入 `test/live_visual/<用例名>.png`（或 .jpg），且主循环实际读图验收（非只看 "All tests passed"）

#### Scenario: 失败路径也尝试留页面截图

- **WHEN** 无头核心 live 用例在浏览中途失败（断言失败/超时/模型 API 错误）
- **THEN** 在 fail 抛出前（try/finally 或 pre-fail capture）仍尝试经 `browser.screenshot` 留图；若浏览器会话已死导致截图不可得，记录日志、不阻断，既有断言与 fail 行为不受影响

#### Scenario: 页面截图不冒充 旧界面框架 场景截图

- **WHEN** 核对某份页面截图证据的来源
- **THEN** 它来自 `browser.screenshot` 通道（被浏览页面的 JPEG），MUST NOT 被引用为窗口版 live 的 旧界面框架 场景渲染证据；窗口版用例的既有验收（RepaintBoundary 捕获 + 旧界面框架 场景视觉线索清单）不被本要求替代