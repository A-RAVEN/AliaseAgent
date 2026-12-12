## Why

原生候选已能独立运行，源码壳、默认发布、测试和管理示例仍有旧工具链依赖。阶段五要求 Rust 全面接管核心和 CLI，移除当前树里的 Dart 与 Flutter 实现，保留数据兼容、操作和配对边界。

## What Changes

- Rust 接管业务进程、会话和群组持久化、配置、模板、工作目录、提示词、后台任务、移动管理和 CLI。
- 接入已迁移的模型、工具、群调度和压缩路径，维持实际请求和历史数据的兼容性。
- 更新桌面壳与发布校验，验证干净目录、依赖、旧版升级和回退。未验证的构建只作为隔离候选，不能替换日常应用。

## Capabilities

### New Capabilities

### Modified Capabilities

- `desktop-build` 规定无旧 SDK 开发构建和独立 DLL 校验。
- `core-health-monitoring` 用原生转储替代虚拟机诊断。
- `rust-core-transport` 与 `web-core-shim` 统一原生进程身份、数据锁和工具初始化。
- `desktop-shell` 源码与发布启动只解析原生核心，移除旧运行时、旧桌面 runner 和图标副本。

- `windows-release-directory` 规定脱离 Dart 的发布目录与运行检查。
- `core-migration-compatibility` 规定原生业务、CLI 的接口与数据兼容验收。

## Impact

涉及 Rust、Windows 桌面壳、CLI、SQLite、发布脚本和文档。继续使用原有 Web、Android 客户端和原生 sidecar。

本次修订同时涵盖源码开发、脚本、测试夹具、工程和文档的退役。历史包和 Git 修订保留回退依据，不维护双实现。正式发布、覆盖用户安装目录和切换公网隧道不在本次操作内。
