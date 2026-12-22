## ADDED Requirements

### Requirement: 独立解析音频输入声明

宿主 SHALL 从有效 modalities.input 独立解析 audio，区分支持、不支持和未知，结合通道、当前模型和预算判定实际能力。

#### Scenario: 仅有输出或视频声明

- **WHEN** 只有 audio 输出、只有视频输入、字段缺失或目录支持但路由不能传音频
- **THEN** 不得根据模型名、输出或视频推定可发送音频。保留原始声明和实际不可用原因，不影响其他模态
