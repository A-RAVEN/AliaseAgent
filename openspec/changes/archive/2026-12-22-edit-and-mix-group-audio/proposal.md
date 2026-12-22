## Why

用户希望把选中的乐句剪成循环配乐，加入效果音并导出试听版本。编辑应保留原件，调整时能从上个版本继续。

## What Changes

- 增加本地音频编辑模块，支持精确裁切、拼接、混音、声像、淡化、均衡、动态处理、响度调整和循环试听。
- 复用授权媒体引用与群播放器，私有试听和公开交付分开。编辑计划可重现，参数可以从 CLI 读取和修改。

## Capabilities

### New Capabilities

- `audio-editing` 非破坏编辑、循环、混音、预听、导出及版本追溯。

### Modified Capabilities

无。只增加独立能力，沿用已有宿主授权与发布规则。

## Impact

推荐第五项。独立依赖第一项和本机 FFmpeg，节拍吸附可选用第二项。无需音乐生成服务、分轨账号或第三方插件即可处理用户素材。

参见[音乐设计](../../../../Docs/music-analysis.md)、[模块边界与验收依据](../../../../Docs/audio-modules.md)和[RealVoice 调研](../../../../Docs/realvoice-reference.md)。
