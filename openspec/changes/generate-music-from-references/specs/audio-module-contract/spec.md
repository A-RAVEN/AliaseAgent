## MODIFIED Requirements

### Requirement: 能力包单独构建和替换

音频契约与实现 MUST 独立于 core-host、聊天数据库及 Web。宿主 MUST 通过契约组合能力，支持无可选音乐模块（含 `music-analysis`、`music-transcription`、`audio-edit` 与 `music-generation`）构建。模块 MUST 只通过受限输入输出、进度、取消和宿主提供的受控服务交互。

#### Scenario: 停用或裁剪 music-generation 模块

- **WHEN** 构建时关闭 `generation` feature 或运行时停用外部音乐生成配置
- **THEN** 核心聊天、视频、本地音频解码、音乐分析、转写与剪辑均不受影响；历史已交付的生成音频仍按原权限可播放与下载
