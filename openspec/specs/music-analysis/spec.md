# music-analysis Specification

## Purpose
TBD - created by archiving change analyze-and-compare-music. Update Purpose after archive.
## Requirements
### Requirement: 独立的本地音乐概览

音乐分析 SHALL 通过独立模块提供 music_overview、read_music_section 和 compare_music，三者有同义 CLI 与用户入口。默认本地运行，按轨道与覆盖范围工作。

#### Scenario: 纯文字成员读取整曲

- **WHEN** 没有原生音频能力、分轨权重或生成器
- **THEN** 可取得时长、局部速度与节拍候选、重复段、动态与时间引用。展开详情前不发送逐帧矩阵，不自动调用音频模型

#### Scenario: 片段重复或无拍

- **WHEN** 两段重复或输入为静音、自由速度、变速音乐
- **THEN** 分开记录重复关系、变化和曲式候选。有歧义时保留候选或按秒定位，不凭平均速度断言每拍位置、拍号或副歌

### Requirement: 乐句和循环精读

读段 SHALL 支持按秒、已定位乐段或可靠拍点展开，返回重音、起音分布、动态、频带、音色与声道信息，给出循环候选和风险。

#### Scenario: 跨接缝回听

- **WHEN** 选择一个乐句并预听循环
- **THEN** 能听到接缝前后，显示尾音、波形跳变或断拍风险，保留准确范围。更正拍点不移动已选原声，单声道不推断声场宽度

### Requirement: 可解释的分段比较

系统 MUST 按关注维度给出两侧原片位置和差异，允许 A/B 对照。原速度、原响度与对齐或匹配后的结果 SHALL 分列。

#### Scenario: 同节奏不同音高与音色

- **WHEN** 比较两段拍点接近但声道或音级分布不同的音乐
- **THEN** 分别显示节奏和其他变化，单个相似度不得替代依据。可切换相应片段，响度匹配不改原件

### Requirement: 长曲计算可继续

计算 SHALL 按版本和覆盖复用分段结果，续算保留原时间，区分局部统计和全局推断。

#### Scenario: 中途取消或修正

- **WHEN** 取回已计算部分后继续、修改拍点或更新算法
- **THEN** 显示实际覆盖，不重复边界事件或丢失密集起音，失效范围和依赖项重新计算，禁止将局部结果当作整曲
