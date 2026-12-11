## Why

Windows 正式版 1.0.0 能接受管理调用，但使用者仍要取源码、准备 Dart 和包配置，才能运行仓库里的 CLI。实际用网关群做工件审查时，第一次分工和后续纠错发生在同一群，调用方事后需要分别核实两次派工的结果。

## What Changes

- 在 Windows x64 正式版根目录交付可直接运行的 `aliasagent.exe`，支持离线帮助和连接已运行的本机核心。同一候选目录完成验收后原样发布，以清单和 CLI 的 SHA-256 核对身份。
- 为全部可调用的 RPC 随包提供结构化帮助，列出参数、返回示例及适用条件；保留现有脚本使用的命令和 JSON 接口。
- 复用带 `clientSendId` 的 `group.send` 发起群任务，支持按这次发送查询、等待、断线后续查，以及核对群主路由、成员执行、公开回复和工具摘要。
- 等待覆盖回执暂时不可见的时间窗口。每次派工独立记录未起跑、部分失败、成功交付和人工重试后的最新结果，保留历次尝试和原发送回执。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `agent-management-cli` 增加全方法离线帮助、任务查询与等待命令。
- `agent-group-chat` 增加按发送标识查询群任务证据的只读接口。
- `windows-release-directory` 把管理 CLI 纳入正式版产物、完整性检查和仓库外验收。

## Impact

涉及 Dart 管理入口、方法帮助表、群执行器、回执及历史读取、Windows 打包和验收脚本，以及管理 CLI 和桌面发布指南。现有桌面、手机和脚本可继续使用原有 RPC。交付载体沿用带版本号的 Windows 发布目录。
