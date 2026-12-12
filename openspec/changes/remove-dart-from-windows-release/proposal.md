## Why

Windows 包仍需要 Dart VM、业务内核和由 Dart 编译的 CLI 才能工作。阶段五要在保留原使用方式、数据与配对边界的前提下让 Rust 版本可以独立交付。

## What Changes

- Rust 接管业务进程、会话和群组持久化、配置、模板、工作目录、提示词、后台任务、移动管理和 CLI。
- 接入已迁移的模型、工具、群调度和压缩路径，维持实际请求和历史数据的兼容性。
- 更新桌面壳与发布校验，验证干净目录、依赖、旧版升级和回退。未验证的构建只作为隔离候选，不能替换日常应用。

## Capabilities

### New Capabilities

### Modified Capabilities

- `windows-release-directory` 规定脱离 Dart 的发布目录与运行检查。
- `core-migration-compatibility` 规定原生业务、CLI 的接口与数据兼容验收。

## Impact

涉及 Rust、Windows 桌面壳、CLI、SQLite、发布脚本和文档。继续使用原有 Web、Android 客户端和原生 sidecar。
