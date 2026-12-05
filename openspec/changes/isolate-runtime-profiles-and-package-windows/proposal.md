## Why

日常聊天占用仓库根的 sidecar.dll 时，开发者无法原地更新并验证新 DLL。当前桌面壳还依赖仓库和 Dart 命令，单独传配置文件不足以隔离数据库、工具文件和桌面实例。

## What Changes

- 提供日常、开发和每次测试的环境选择，统一向壳、核心和工具传递数据目录、工作区与实例身份。保留日常环境现有会话和配置。
- 将现有桌面壳、可独立运行的核心、Web 和工具资源组装成可搬移的 Windows x64 版本目录，支持同一用户边使用日常版边开发。
- 增加共存、迁移、缺件和无开发工具环境的验收。安装包、自动更新与更新服务另期设计。

## Capabilities

### New Capabilities

- `runtime-environments` — 三种环境的选择、数据归属、测试凭据与隔离边界。
- `windows-release-directory` — 构建和运行版本化目录，验证其完整性、可搬移性及升级时的数据保留。

### Modified Capabilities

- `desktop-shell` — 双击启动可定位发布产物，按环境识别同一桌面实例和固定端口。
- `web-core-shim` — 核心支持从发布目录及指定环境启动，保留源代码入口与同环境锁语义。
- `core-health-monitoring` — 各环境分别写入与读取自己的健康、日志和崩溃现场。

## Impact

涉及 C# 壳与启动脚本、Dart 核心及 SQLite、C++ sidecar、外部 Codex/MCP 子进程、WebView2 数据与自动化测试。发布目录跟踪程序资源，已有用户数据继续留在用户目录。
