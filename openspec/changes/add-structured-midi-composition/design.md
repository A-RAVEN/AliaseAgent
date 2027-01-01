## Context

`rust/music-transcription` 已依赖 `midly = "0.5.3"` 并将转录后的单声部旋律导出为标准 SMF `.mid` 经 `audio_outputs` 交付。但目前缺少「从零编写多轨编曲 MIDI」以及「按小节局部修订某条轨」的确定性工具。

## Goals / Non-Goals

- **Goals**：
  1. 提供面向 LLM 友好的结构化 JSON 乐谱输入（基于小节/拍点而非裸 tick），由 Rust `midly` 确定性编译为 Format 1 多轨标准 `.mid`；
  2. 支持基于已有 `.mid` 成品 ID（含调用方自身尚未公开分享的私有 `.mid` 草稿）的**局部小节修订**；
  3. 保持严格权限与零依赖打包：`.mid` 编写纯 Rust 零外部依赖；可选 WAV 试听仅在显式配置了本机 `fluidsynth` 与 `.sf2` 路径时受控执行（无 shell 拼接 + 30 秒超时 + 体积上限 + 零下载）。
- **Non-Goals**：
  - 不打包分发 FluidSynth 可执行文件或任何 SoundFont（`.sf2`）音色库；
  - 不修改 Web 界面或新增钢琴卷帘/乐谱编辑器（`.mid` 复用现有附件卡片下载，渲染后的 WAV 复用现有播放器）。

## Decisions

### 1. 结构化 JSON 乐谱契约（`music-transcription::compose`）

输入对象 `MidiScoreSpec`：
- 全局：`title`、`bpm`（20–300，支持可选 `tempoChanges`）、`timeSignature`（如 `"4/4"`、`"3/4"`、`"6/8"`）、`keySignature`（可选）、`ppq`（默认 480）。
- 轨道数组 `tracks[]`：`name`、`channel`（0–15；`drums: true` 自动固定通道 9 即 GM 10 通道）、`program`（GM 音色 0–127）、`events[]`（单音 `{bar, beat, durationBeats, pitch, velocity}`、和弦 `{bar, beat, durationBeats, notes, velocity}`、控制器 `{bar, beat, cc, value}`；`pitch` 支持 `0..=127` 或音名 `"C4"`/`"F#3"`/`"Bb4"`）。
- 局部修订模式：`baseMidiId` + `patchTracks[]`（按轨名与小节区间 `[fromBar, toBar]` 替换事件，未改动轨道与小节逐音保留）。
- 校验与输出：越界音高、非法音名、负时长或空轨明确报错；返回 `{ midiBytes, sha256, trackCount, barCount, noteCount, durationMs, warnings }`。

### 2. `audio_outputs` 溯源兼容、所有权口径与工具接线

- **`audio_outputs::sources` 放行合法原创 `origins = []`**：`audio_outputs.rs:34-41` 保持对非数组结构的拒绝以及跨群 `target != sid` 守卫，但允许空数组 `[]` 表示全新原创作品（零外部原声来源）；
- **无 `baseMidiId` 时的归属口径**：
  - 群成员调用 `music_compose_midi` 自动归属当前群 `sid`、作者 `member` 与活跃 `execution`，写入 `videos` 与 `audio_outputs`；
  - CLI/桌面调用 `music.compose` 时可选传 `groupId`：传入 `groupId` 则写入该群 `audio_outputs`（用户草稿可经 `group.send(videoIds)` 分享），不传 `groupId` 则仅写入本机私有 `videos` 草稿（`session_id = NULL, author = NULL`，不写依赖 `sessions(id)` 外键的 `audio_outputs`）；
- **修订未分享私有草稿**：当提供 `baseMidiId` 时，允许读取同群公开 `.mid` 或**调用方本人创建的私有 `.mid` 草稿**（校验 `videos.author == member` 或用户自有草稿 `author IS NULL`），严禁跨群或读取他员未公开私有草稿；
- **独立分发与完整工具接线**：`music.compose` 与 `music.midi.render`（入参字段名固定为 `midiId`）在 `rpc.rs` 独立路由至 `transcription`，不走 `music::rpc` 强要求的 `audioId`；在 `chat/model/media.rs` 为 `music_compose_midi` 建立可选 `baseMidiId` 分支（缺省时仍严格执行活跃工作授权校验 `turn.work_execution` + `work::recheck`，绝不跳过鉴权）；完整注册于 `tool_definitions.json`、`store/template_fields.json`、`store/video_tools.rs`（含 `choices()` 排除列表）、`chat/work/proof.rs`（`produces_media`/`artifact`/`label`/`resource_fields`）、`bin/aliasagent/methods.json` 与 `tests/fixtures/public_extensions_v1.json`。

### 3. 专用 `midi_preview` 配置 RPC 与可选 FluidSynth 渲染

- 配置写入走专用桌面独占 RPC **`music.midi.setPreviewConfig`**（接受 `{ fluidsynthPath, soundfontPath }` 或 `null` 清空，不走 `config.save`）；
- **磁盘存在性检查时机**：`store/config.rs` 的 `normalize()` **只做类型与结构校验，严禁在启动读配置时检查磁盘文件存在性**（防止日后卸载 FluidSynth 导致应用无法加载 `config.json`）；仅在 `music.midi.setPreviewConfig` 保存时与 `music.midi.render` 执行前核验两路径均为已存在常规文件；
- **移动端边界与脱敏**：`music.compose`、`music.midi.render`、`music.midi.setPreviewConfig` 均不入 `check_mobile` 白名单（配对移动端统一返回 `-32601`）；`rpc.rs` 向 `config.get` 传递 `device` 标识，当 `device.is_some()` 时脱敏移除 `midi_preview` 绝对路径仅保留 `configured: bool`；
- **降级与渲染语义**：`music.midi.render({ midiId })` 未配置时返回明确错误；`music.compose({ ..., renderPreview: true })` 未配置时仍正常产出 `.mid` 并在返回中附 `previewSkippedReason` 降级提示（不丢弃已编曲的 `.mid`）。渲染执行无 shell 子进程、30 秒超时与字节上限，输出字节经公开 `audio::probe(core, &bytes)`（加 RIFF/WAVE 头校验）验证后落为私有 WAV。

## Risks / Trade-offs

- **无 FluidSynth 环境的试听体验**：未配置时仅输出标准 `.mid`（可在群聊附件卡片下载查看），不伪造 WAV 音频。
- **局部小节修订解析范围**：支持标准 Format 0/1 SMF 解析与按轨/按小节替换，损坏 MIDI 直接报错。
