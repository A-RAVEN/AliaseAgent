## Why

AliasAgent 只为成员分开 SQLite 目录，日常版和开发版的 Codex 仍把原生会话写入用户的 Codex 主目录。工作群的后台对话会占据桌面侧栏。用户希望保留每位成员的续聊能力，并让自己的 Codex 列表只出现自己创建的工作。

## What Changes

- 为各环境下的成员、旧单聊及模型查询分配独立 Codex 存储。统一发现、协议检查与执行的路径，保留运行器关闭和工具授权规则。
- 在受信任的 Codex 上复用兼容的现有登录。普通测试不借用真实账号，不向成员复制桌面配置、登录文件或 MCP 密钥。
- 旧记录只按 AliasAgent 已存线程 ID 核对。验证独立副本能在原线程完成后续轮次后，才允许归档对应的原记录。缺少归属证据时保留原件，保护用户自行创建的线程。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `external-harness-agent` 增加 Codex 存储边界、登录复用和历史线程迁移的约束。

- `provider-model-discovery` 只回退到当前环境独立 Codex 目录的模型缓存。
- `user-documentation` 同步独立登录、缓存位置与旧线程恢复说明。

## Impact

涉及 Rust 核心 Codex App Server、模型缓存、原生图片读回、受管进程、验收及使用说明。沿用现有 provider、成员与线程 ID，不引入新的用户配置表单，不改变其它运行器。
