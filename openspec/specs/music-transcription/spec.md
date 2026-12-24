# music-transcription Specification

## Purpose
TBD - created by archiving change deepen-music-transcription. Update Purpose after archive.
## Requirements
### Requirement: 调性与和弦按区间估计

细读模块 SHALL 提供音级分布、调性与和弦候选及变化时间，允许无拍、转调、无和弦和多个解释。

#### Scenario: 没有明确和声

- **WHEN** 只有单旋律、静音或几个解释接近
- **THEN** 展示音级依据和不确定范围，不凭单个音补全唯一和弦。可以回听原片

### Requirement: 音符草稿可校对和导出

模块 SHALL 对清晰旋律提取音高、起止、休止和速度映射，在原片定位或比较相对音程。用户可通过对话提出校正、核对和下载需求，成员通过工具执行。MIDI 导出与校对 MUST 保留原始值和版本。

#### Scenario: 同一乐句移调或校正

- **WHEN** 对两段移调旋律进行比较，校正一个音再导出
- **THEN** 同时显示真实音高差与相对走向。可核对对应音符，导出采用选定版本，不覆盖原片或原始估计。CLI 可做相同操作

#### Scenario: 用户想拿到校正后的谱面

- **WHEN** 成员已获准并显式交付指定版本的 MIDI
- **THEN** 用户可直接下载该版本，无需操作音符编辑器。原始估计和校正仍可按权限追溯，未交付的其他版本保持私有

### Requirement: 可选声部和风格能力

分轨、乐器时间标签、复调转写和风格检索 MUST 能独立登记和停用，结果保留来源、模型版本、活动区间及候选性质。

#### Scenario: 分轨可用或缺失

- **WHEN** 读取声部或检索相近风格
- **THEN** 可用时按原声道处理，允许独立试听及授权导出。缺失时说明影响，保留本地音符与和声入口。不得直接比较不兼容向量、把串音断言为真实乐器或用文字补造音轨
