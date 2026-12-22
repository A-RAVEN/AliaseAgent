# group-audio-timeline Specification

## Purpose
TBD - created by archiving change add-group-audio-timeline. Update Purpose after archive.
## Requirements
### Requirement: 一次发送和原声回听

核心 SHALL 支持至少 WAV、MP3、FLAC 与现有 MP4 音轨，保留原件、轨道与声道。Web、管理 CLI 和成员操作 MUST 复用相同权限及资源标识。

#### Scenario: 路径紧邻问题

- **WHEN** 用户选取音频或粘贴带引号、无引号及紧邻中文的明确路径后发送
- **THEN** 生成可移除草稿，提交后原消息有一个播放器。重试不重复附件，绝对路径不外发，重开后可定位同一原件

#### Scenario: 无法识别或解码

- **WHEN** 存在路径歧义、损坏音频或不支持的格式
- **THEN** 保留文字和已选项，可重选或移除。未经明确选择不得把失败路径作为普通文本发送

### Requirement: 按轨道和采样点定位

实现 SHALL 记录音轨、采样率、布局、起始偏移和实际读取的半开区间，支持视频直接选轨。分析副本 MUST NOT 替代原件。

#### Scenario: 片段位于两帧之间

- **WHEN** 在有偏移的视频里请求不对齐画面的音频范围
- **THEN** 精确到可用解码采样点，报告实际范围和误差。时间戳播放定位原片，不吸附到下一画面或重置时间原点

#### Scenario: 本地音频读取

- **WHEN** 成员只支持文字，需定位短响、低电平、稳定音调或寻找类似声音
- **THEN** 返回时间与测量依据。相似片段或分类结果标为候选。无音轨、静音、未分析和部分覆盖各自明确，不自动请求其他模型

### Requirement: 原声输入和可追溯历史

宿主 MUST 仅对许可的原生输入通道交付授权范围，记录实际出站、预算和失败。历史 SHALL 保留引用及覆盖，禁止随每轮重复上传。

#### Scenario: 原生回听不可用

- **WHEN** 目录不明、路由受限、预算不足或服务拒绝
- **THEN** 保留本地分析，说明未发送或拒绝。压缩后按权限重新取片，不能把文字测量记成已听原声或自动换服务
