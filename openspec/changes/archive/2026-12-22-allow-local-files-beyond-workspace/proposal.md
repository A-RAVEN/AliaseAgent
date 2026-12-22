## Why

群成员收到本机其他目录的文件路径后，被工作区边界拦截，无法直接工作。

## What Changes

- **BREAKING** 工作区改为内置文件工具及消息引用预览的相对路径基准。允许本机绝对路径、父目录和外部搜索根。
- 保留工具授权、文件版本检查和受控资源可见性。命令工作目录与第三方工具不变。

## Capabilities

### Modified Capabilities

- `basic-tools` 读取和列目录
- `file-edit-tools` 写入和编辑
- `file-search` 搜索根
- `tool-execution-tests` 外部样本
- `image-read-tool` 图片读取与回放
- `chat-reference-preview` 可见消息引用

## Impact

C++ sidecar、Rust 核心、外部桥、工具说明和使用指南。授权工具可触及当前系统账号有权访问的更多文件。
