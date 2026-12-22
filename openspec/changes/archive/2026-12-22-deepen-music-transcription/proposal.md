## Why

用户想了解和声走向、提取旋律或保留伴奏。只给整曲速度和风格标签，无法定位某一小节，更无法直接交给编曲工具。

## What Changes

- 提供可单独启停的音乐细读能力，包含调性、和弦候选、音符、旋律比较、MIDI 草稿。
- 保留多声部和乐器识别的不确定性。分轨、乐器分类与风格特征均通过可选引擎接入，支持独立试听和追溯。
- 沿用音乐读段与对比入口，用户无需逐个配置算法。

## Capabilities

### New Capabilities

- `music-transcription` 声部、和声、音符、乐器与风格比较及 MIDI 导出。

### Modified Capabilities

无。只增加独立能力，沿用已有宿主授权与发布规则。

## Impact

依赖第二项提供的原片时间和拍点。基础调性和清晰单旋律采用本地算法。当前未确认已安装可分发的分轨、分类或多音转写权重，相关真实质量没有验证依据。

参见[音乐设计](../../../../Docs/music-analysis.md)、[模块边界与验收依据](../../../../Docs/audio-modules.md)和[RealVoice 调研](../../../../Docs/realvoice-reference.md)。
