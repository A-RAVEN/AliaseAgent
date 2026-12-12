## ADDED Requirements

### Requirement: Windows 新发布目录包含经校验的 Rust 启动链
新 Windows x64 发布 SHALL 在清单中明确声明 Rust 传输及宿主文件，将宿主、生产 Dart worker 的 VM 与 kernel 和现有运行依赖打入同一版本目录并核验。合法旧布局 SHALL 保留已定义的 Dart 格式。含有新版 Rust 宿主清单项但缺失传输声明的包 MUST NOT 被识别为旧版。发布壳 SHALL 保留默认 daily 和显式 dev、test。

#### Scenario: 完整目录可独立运行
- **WHEN** 在无 Dart 或 Flutter SDK 的 Windows x64 环境运行完整候选目录
- **THEN** 壳启动同包 Rust 宿主和 Dart worker，桌面 Web 与管理 CLI 能连接同一个核心，程序目录保持只读可用

#### Scenario: 旧布局和损坏新布局分别处理
- **WHEN** 校验旧清单，或者新清单的 Rust 声明缺件、越界、未知或哈希错误
- **THEN** 可识别合法旧布局，损坏新布局在启动前报告具体原因，且不尝试启动替代核心

### Requirement: 前一版本可显式同根回退
候选 SHALL 维持前一版本的数据可读写性及数据锁互斥。运行过程 MUST NOT 自动改用前版或同时启动另一核心。

#### Scenario: 前版、候选和前版顺序打开同一隔离数据根
- **WHEN** 从前一版本保留的配置及会话启动候选，完成新会话和资源写入，再完全退出候选并以原版本重新打开
- **THEN** 两次切换均从同一数据根读回既有及新增历史与附件，前一版本仍可写入，任一时刻只有一个核心持有读写权
