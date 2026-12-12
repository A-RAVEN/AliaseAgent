# 测试流程与规范（Testing Guide）

> 本文档是 AliasAgent 测试的**权威约定**。写一个新功能时，先读本文档确定该功能该放哪层、怎么测、规范是什么，别漏掉测试用例维护，也别写错测试。
> 相关文档：`DEBUGGING.md`（崩溃/日志/ASan）、`CLAUDE.md`（测试可观测性规则）。

---

## 选择验证范围

先按变更、制品散列、数据根和操作 ID 查证据，按缺口选择下列命令。不要照表重跑。协议与组件测试不代替 GUI 验收。涉及真实核心时，先盘点全部实例，串行执行并核对清理。构建前置见 [README](../README.md)。

| 层 | 位置 | 覆盖 |
|---|---|---|
| 核心和 CLI | `rust/core-host/src`、`rust/core-host/tests` | 配置与数据隔离、持久化、派工、摘要与投影、工具授权、取消、方法和错误合同 |
| 原生 DLL | `sidecar/test`、Rust gateway | Catch2、FFI、流式回调、取消与载体关闭 |
| Web | `web/src`、`web/test` | Vitest 组件和状态断言 |
| 桌面壳 | `shell/test/AliasAgent.Desktop.Tests` | 预检、归属、端口、托盘、就绪、进程监督和事件包 |
| 跨进程 | `test/integration`、`web/e2e` | CLI、原生宿主和业务 worker、冻结的聊天和压缩协议、本机与配对传输 |
| 真实产品 | 管理 CLI 与双端只读截图 | 实际模型、会话、任务交付、工具调用和界面呈现 |

### 构建和组件

```powershell
.\run.bat -BuildOnly
python scripts/check_native_sources.py
cargo test --locked --manifest-path rust/core-host/Cargo.toml -- --test-threads=1
# 上面默认跳过的真实网关 DLL 用例
$version = (Get-Content build/dev-native/current.txt -Raw).Trim()
$env:ALIASAGENT_TEST_GATEWAY_DLL = (Resolve-Path "build/dev-native/$version/sidecar.dll").Path
cargo test --locked --manifest-path rust/core-host/Cargo.toml --bin aliasagent-core gateway::tests -- --ignored --test-threads=1
Remove-Item Env:ALIASAGENT_TEST_GATEWAY_DLL
npm --prefix web test
npm --prefix web run test:native-harness
dotnet test shell/AliasAgent.Desktop.sln -c Release --filter 'FullyQualifiedName!~FiMatrixTests'
cmake --build sidecar/build/windows --config Release --target sidecar_tests
ctest --test-dir sidecar/build/windows -C Release --output-on-failure
```

### 进程和协议

```powershell
.\test\integration\management_cli_smoke.ps1
.\shell\dist\AliasAgent.Desktop.exe --selftest
node web/e2e/core_compatibility.mjs --report "$env:TEMP/aliasagent-source.json"
# $program 指向待验的完整版本目录
node web/e2e/core_compatibility.mjs --release $program --report "$env:TEMP/aliasagent-release.json"
.\scripts\test_native_release_inventory.ps1 -ProgramRoot $program
```

管理冒烟在临时 test 数据根用一个核心验证 profile、端口、模板和参数错误。协议场景用环回模型和独立根，按需用 `--scenario chat` 或 `--scenario compaction` 只验缺项。每项检查退出码、报告、PID 与监听释放。故障矩阵用 `dotnet test shell/AliasAgent.Desktop.sln -c Release --filter FullyQualifiedName~FiMatrixTests`，按具体方法筛选。使用 `ALIASAGENT_FI_KEEP=1` 留存现场，禁止上传 dump。

### Android 和版本兼容

配对传输夹具 `paired_mobile_transport.mjs`、`paired_mobile_persistence.mjs` 需要原生宿主和带 `mobile-fixture` feature 的专用构建。使用单独 Cargo target 目录，禁止将夹具发布。TLS 仅用于隔离根和测试设备。旧版回退只从保留的完整前版目录运行，先确认旧进程和监听均已释放。运行环境、配置与回退步骤见[桌面壳指南](user-guide/desktop-shell.md)。无 SDK 净机与公网原设备续连单列。

## GUI 功能的桌面与移动端验收

使用[管理 CLI](user-guide/agent-management-cli.md)执行所有产品操作。场景以现有操作清单为覆盖基线，记录实际命令、返回、会话或资源标识，以及隔离数据根。保存、恢复或跨端共享场景须核对同一标识的数据读回。CLI 缺少相应操作或只读截图无法取得时，记录具体缺口并保持待验。禁止 Computer Use、人工鼠标验收及用浏览器脚本或 ADB 输入操作产品。

每项 GUI 验收须截图。在实际桌面界面或 Android 客户端核对同一数据根、同一标识所呈现的 CLI 操作结果，以非交互命令只读截取实际窗口或屏幕。分别记录截图路径、构建版本、实际来源（Windows 原生窗口、桌面浏览器、Android 真机或模拟器）及可证实状态。排除有效邀请码、二维码、凭据和私人内容。组件图、历史鼠标截图与 CLI 日志只可保留为各自的独立证据。缺少本轮真实界面截图时，自动化结果单独记录，GUI 项保持待验。

全团队同时最多启动一个测试应用实例。复用该实例及其正常派生核心；需要切换时先关闭本组实例并确认退出，再使用同一隔离数据根继续。对需要同时运行两个应用或不能在单实例条件下获得同根截图的项目，记录限制并保留待验。每组结束时核对本组派生进程和监听已退出，保留用户原先运行的应用。

使用组件测试断言渲染、交互状态和布局，使用 CLI 或协议回归断言状态写入、安全边界、查读和重连。每端只计入该端实际覆盖。托盘打开、托盘退出及桌面重启核心属于 Windows；Android 的断连提示和核心恢复后重连单独记录。

## 可观测性与验收规范

- 模型驱动测试在断言前及失败路径保存实际工具名、输入、结果、状态、最终回复和涉及文件的最终状态。凭据脱敏，无调用时明确记录。报告本轮实际行为，不只打印通过或失败。
- 外部服务不可用、无凭据、无设备须记录为未验。内部错误、断言失败和超时均保留原始错误与现场。不能用跳过替代失败。
- 记录最后成功点、首个失败点、进程身份、退出码和时间。先修复证据缺失再定位业务故障。检查当前数据根的 `core.heartbeat`、壳日志、`logs/incidents` 与对应进程转储。调试时只改能区分原因的一个条件。组件输出、CLI 回执与原始截图分别留存。
- 设置 `ALIASAGENT_LOG_LEVEL=trace` 可观察原生接口和 SSE。只在隔离环境启用，日志和 dump 按敏感资料处理。ASan 只用于 `sidecar_tests`。详见 [DEBUGGING](../DEBUGGING.md)。

### 3.4 禁止改验收标准 / 诚实报告
- **禁止修改验收标准**：不得为通过而改测试代码 / tasks.md / spec / design，含隐藏用例、删失败测试、**批量打勾**、降断言标准、改 spec 使代码"符合"。
- **诚实报告**：不得 `[.]` 隐藏、删失败用例、批量勾选不逐条核、报"X/Y 通过"而藏掉没过的。
- **范围纪律**：只改本 change 文件;新代码破坏既有文件 → 停下报告，不擅自修(除非批准)。

### 3.5 禁"手动验证 / 用户参与"任务（硬规则）
- 任何任务都不能是"需要用户跑/用户来"。**任何"手动验证"形式本身禁止**，必须改成"主循环跑 <具体命令/测试>"(单测/集成测/构建+跑命令)。
- 写任何任务前自问："这条我能不能用自己工具跑掉？"能→写自测;不能→如实报环境阻断 + 需要什么，绝不写成人肉任务。
