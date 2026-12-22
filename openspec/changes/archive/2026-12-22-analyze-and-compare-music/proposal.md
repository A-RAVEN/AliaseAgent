## Why

用户想知道两段配乐哪里像、哪一段可以循环。纯文本成员必须能根据本地测量给出可回听的依据，不需要先购买音频问答服务。

## What Changes

- 单独提供音乐分析模块，包含节奏、曲式、音色、动态和循环候选，支持按秒或按拍展开。
- 区分原速和对齐后比较，提供逐段差异与双向回听。按需分析并复用已算范围。
- 提供三个稳定的读取入口，保留程序判断、原始依据和可能的多解。

## Capabilities

### New Capabilities

- `music-analysis` 概览、局部精读、比较、循环接缝和回听。

### Modified Capabilities

无。只增加独立能力，沿用已有宿主授权与发布规则。

## Impact

依赖第一项的媒体契约和授权，不依赖生成或分轨模型。使用现有 PC、受控音乐样本、独立 Rust 模块、宿主适配及 Web 和 CLI。

参见[音乐设计](../../../../Docs/music-analysis.md)、[模块边界与验收依据](../../../../Docs/audio-modules.md)和[RealVoice 调研](../../../../Docs/realvoice-reference.md)。
