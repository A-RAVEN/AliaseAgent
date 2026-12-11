## Why

迁移 Windows 核心时，能启动进程不足以证明用户原有的对话、工具和群成员行为可用。需要在更换实现前留下可重复的行为参照，用同一套输入和断言验收后续候选。

## What Changes

- 提供可选择核心可执行文件的隔离验证入口，使用现有 WebSocket/JSON-RPC、受控模型和本机临时数据。
- 固定单聊工具时序、群主派工与任务恢复、上下文压缩后成员身份和可见范围的检查。
- 记录 Dart 参考运行结果和候选复测方式。

## Capabilities

### New Capabilities

- `core-migration-compatibility`：为核心迁移建立可在不同构建之间复用的行为验收。

### Modified Capabilities

无。

## Impact

影响测试入口、测试数据和测试指南。产品协议、正式版程序与用户数据继续按原方式运行。
