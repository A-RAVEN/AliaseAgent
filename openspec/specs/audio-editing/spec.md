# audio-editing Specification

## Purpose
TBD - created by archiving change edit-and-mix-group-audio. Update Purpose after archive.
## Requirements
### Requirement: 独立编辑与版本

编辑模块 MUST 能在没有音乐分析或生成器时处理获准原声，按采样范围、轨道偏移、增益、声像、均衡、动态和淡化保存版本。

#### Scenario: 裁切并叠加效果音

- **WHEN** 从音频或视频选择片段、拼接和混合不同采样率的素材
- **THEN** 按原时间和选定输出布局渲染，未选段不混入。可回到旧版本，不修改原件，用户、工具和 CLI 使用同一计划

### Requirement: 预览与循环输出一致

预览和正式导出 SHALL 使用相同的参数版本、声道映射和接缝计算，说明周期、响度、尾音与削波风险。

#### Scenario: 试听一段循环

- **WHEN** 调整交叉淡化和目标响度后试听并导出
- **THEN** 可连续跨越两个接缝，显示处理后的实际时长。导出与当前版本一致，不隐式改动声道或截断尾音

### Requirement: 导出与发布分离

宿主 MUST 分开授权试听、写文件和群内交付。失败或取消时保留编辑计划和上一成功版。

#### Scenario: 输出冲突、取消或权限变化

- **WHEN** 目标已存在、来源不再可用或渲染中止
- **THEN** 不得覆盖未授权文件、发布半成品或继续读取撤权来源。显示影响与继续方式，可从已保存计划另存
