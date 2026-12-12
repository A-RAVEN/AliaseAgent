## Why

阶段 1A–1C 已在隔离候选中验证 Rust 传输。Windows 发布壳仍直接启动 Dart，用户需要可独立运行、能保留日常数据并可回退到前一版的成品。

## What Changes

- Windows x64 新发布目录从同包启动 Rust 宿主和 Dart 业务 worker，沿用桌面壳、Web、管理 CLI 和 Android 客户端。
- Shell、CLI、Rust 和 worker 使用同一次运行身份与同一数据根。保持 Dart 为唯一业务读取与写入进程，现有数据锁继续排除并行核心。
- 就绪和运行诊断区分本机监听可达、业务正常应答、业务无响应或退出。证实候选失败时释放端口与子进程。
- 发布检查覆盖旧版目录识别、新包离线运行，以及前一版和候选同根顺序切换。启动故障须明确报错，禁止自动切换传输实现或启动另一个核心。
- 复用 1A–1C 已通过的业务、资源、移动验证；新增一次覆盖发布壳实际边界的长时检查。按现行 CLI 与真实 GUI 截图规则记录受影响界面，不访问日常账户。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `windows-release-directory`：新发布包的 Rust 宿主清单、兼容旧版及同根回退。
- `rust-core-transport`：由正式发布壳启动并监管，保持原有业务与客户端协议。
- `desktop-shell`：启动和故障反馈区分监听、业务应答及退出。

## Impact

`shell/AliasAgent.Desktop` 启动、健康与发布清单识别；`rust/core-host` 运行入口；Dart worker 的运行环境与标准流；Windows 构建及发布验收脚本。Dart 继续持有 SQLite、配置与业务读写权。业务迁移、Android 改版与正式分发不在此切片。
