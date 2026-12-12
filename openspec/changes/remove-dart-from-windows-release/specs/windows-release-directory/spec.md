## ADDED Requirements

### Requirement: Windows 正式原生目录脱离 Dart

Windows 原生发布目录 SHALL 独立提供 Rust 核心、业务实现和管理 CLI，保持发布壳、Web、原生工具和资源的完整性，不能从仓库或机器上的 Dart 工具链补件。

#### Scenario: 在独立目录运行

- **WHEN** 从仓库外启动 Windows 原生目录并通过包内 CLI 执行实际操作
- **THEN** 程序及子进程不加载 Dart、快照或内核文件，进程树、监听、关停与错误取证可验证

#### Scenario: 需要的原生产物缺失

- **WHEN** 校验发现核心、CLI、原生依赖或资源缺件
- **THEN** 明确指出缺件或损坏项，拒绝使用不完整目录
