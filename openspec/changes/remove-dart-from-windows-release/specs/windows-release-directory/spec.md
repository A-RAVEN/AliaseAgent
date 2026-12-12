## ADDED Requirements

### Requirement: Windows 正式原生目录脱离 Dart

Windows 原生发布目录 SHALL 独立提供 Rust 核心、业务实现和管理 CLI，保持发布壳、Web、原生工具和资源的完整性，不能从仓库或机器上的 Dart 工具链补件。

#### Scenario: 在独立目录运行

- **WHEN** 从仓库外启动 Windows 原生目录并通过包内 CLI 执行实际操作
- **THEN** 程序及子进程不加载 Dart、快照或内核文件，进程树、监听、关停与错误取证可验证

#### Scenario: 需要的原生产物缺失

- **WHEN** 校验发现核心、CLI、原生依赖或资源缺件
- **THEN** 明确指出缺件或损坏项，拒绝使用不完整目录

### Requirement: 原生构建是唯一默认路径

标准发布脚本 SHALL 在无引擎选择参数时构建 Rust 宿主、Rust 业务进程和 Rust CLI，拒绝混入旧运行时或测试夹具。源码根、发布目录、用户数据和测试目录 MUST 保持隔离。

#### Scenario: 默认构建和回退
- **WHEN** 执行默认构建并检查完整性，随后需要回到历史版本
- **THEN** 构建无需旧 SDK，回退依赖历史完整包和兼容数据或备份，新壳不尝试运行旧内核

## MODIFIED Requirements

### Requirement: Windows 新发布目录包含经校验的 Rust 启动链
新 Windows x64 发布 SHALL 在清单中明确声明 Rust 传输及宿主文件，将宿主、原生 Rust worker 和 CLI 和现有运行依赖打入同一版本目录并核验。历史目录 SHALL 由各自完整版本处理。含有新版 Rust 宿主清单项但缺失传输声明的包 MUST NOT 被识别为旧版。发布壳 SHALL 保留默认 daily 和显式 dev、test。

#### Scenario: 完整目录可独立运行
- **WHEN** 在无 Dart 或 Flutter SDK 的 Windows x64 环境运行完整候选目录
- **THEN** 壳启动同包 Rust 宿主和原生 Rust worker，桌面 Web 与管理 CLI 能连接同一个核心，程序目录保持只读可用

#### Scenario: 旧布局和损坏新布局分别处理
- **WHEN** 校验旧清单，或者新清单的 Rust 声明缺件、越界、未知或哈希错误
- **THEN** 当前校验拒绝旧布局，损坏新布局在启动前报告具体原因，且不尝试启动替代核心
