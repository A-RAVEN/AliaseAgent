## Why

大语言模型直接输出裸二进制 MIDI 或手工换算 tick 偏移极易出错，而依赖外部 Python 环境又会引入安装门槛。仓库中 `rust/music-transcription` 已经引入了 Rust 的 `midly`（`0.5.3`）并打通了群聊 `.mid` 附件交付体系。补充一套内置结构化 MIDI 编曲工具，可以让 Agent 按「轨名 / GM 乐器 / 小节拍点 / 和弦 / 力度 / 踏板 CC」直接写出标准多轨 `.mid` 并局部修订小节；当用户本机显式配置了 `fluidsynth` 与 `.sf2` 音色库路径时，还可就地渲染试听 WAV 与本地音乐分析形成闭环。

## What Changes

- **结构化多轨 MIDI 编译与局部修改（`rust/music-transcription/src/compose.rs`）**：在既有 `music-transcription` crate 内新增纯确定性 MIDI 编译器与乐理基础校验（速度 BPM、拍号、调号、轨名、GM Program 0–127、打击乐通道 10、音符/和弦按小节+拍点定位、力度、延音踏板 CC64、局部替换指定小节区间），零新增第三方依赖（直接复用 `midly`）。
- **宿主 RPC、CLI 与 opt-in 群工具**：新增桌面独占 RPC `music.compose`、`music.midi.render`、`music.midi.setPreviewConfig` 与对应默认关闭的 opt-in 群工具 `music_compose_midi`（受 `tool_overrides` 管理，须活跃群工作授权内执行），输出不可变 `.mid` 写入媒体库与 `audio_outputs`（明确放行原创 `origins = []` 及修订调用方自身未分享私有 `.mid` 草稿），复用既有群内显式分享、`.mid` 附件卡片展示与下载。
- **可选本机 FluidSynth WAV 试听渲染（零内置引擎）**：通过桌面独占 RPC `music.midi.setPreviewConfig` 在 `config.json` 显式配置可选的 `midi_preview`（`fluidsynthPath` + `soundfontPath`，对配对移动端 `config.get` 脱敏隐藏路径，不改 `config.save` 契约）；未配置时绝不扫描本机或自动下载任何引擎/音色库，`.mid` 编写本身零依赖照常工作。

## Capabilities

### New Capabilities

- 无（增量扩展现有 `music-transcription` 能力）。

### Modified Capabilities

- `music-transcription`：新增结构化多轨 MIDI 编写、局部小节修订与可选显式本机 FluidSynth WAV 试听渲染能力。

## Impact

- **Rust**：新增 `rust/music-transcription/src/compose.rs`；修改 `rust/music-transcription/src/lib.rs`、`rust/core-host/src/native/{transcription.rs,music.rs,audio_outputs.rs,video.rs,rpc.rs,tool_definitions.json,store/config.rs,store/video_tools.rs,store/template_fields.json,chat/model.rs,chat/model/media.rs,chat/work/proof.rs}`、`rust/core-host/src/bin/aliasagent/methods.json`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **Web**：**零修改**（本 change 仅走 CLI/RPC 与群成员工具，沿用既有 `.mid` 附件卡片与下载及 WAV 播放器）。
- **与并行变更边界**：与 `generate-music-from-references` 共享 `audio_outputs.rs`（共同放行合法 `origins=[]`）与 `rpc.rs`/`methods.json`，功能域与命名空间完全独立；与 Sidecar、隔离工作区及纯 Web 变更零重叠。
