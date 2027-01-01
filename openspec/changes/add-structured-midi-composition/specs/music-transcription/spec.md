## ADDED Requirements

### Requirement: 结构化多轨 MIDI 编曲与局部小节修订

`music-transcription` 模块 SHALL 提供纯确定性多轨 MIDI 编译器（基于既有 `midly` 依赖），接受按小节/拍点组织的全局速度、拍号、多轨 GM 乐器、单音/音名、和弦、力度与 CC 控制器描述，输出标准 Format 1 `.mid` 字节及轨道/小节/音符统计；并 SHALL 支持基于本群公开或调用方本人私有 `.mid` 草稿（`baseMidiId`）按轨名与小节区间局部修订，保留未修改轨道与小节。`audio_outputs` 溯源校验 SHALL 放行合法原创空数组 `origins = []` 同时维持跨群隔离与他员私有隔离。

#### Scenario: 多轨结构化编曲输出有效 MIDI

- **WHEN** 用户经 CLI `music.compose` 或已获授权的群成员调用 `music_compose_midi` 提交包含旋律轨、和弦轨与通道 10 鼓轨的结构化乐谱
- **THEN** 模块生成可解析的 Format 1 `.mid` 文件并保存为发起方私有成品，返回准确的轨数、小节数、音符数与预计时长；仅经显式分享操作后才进入群公开消息供附件卡片查看与下载

#### Scenario: 基于既有私有或公开 MIDI 局部修订指定小节

- **WHEN** 调用方提供本群有权访问或本人创建的未分享私有 `baseMidiId` 并指定仅替换某轨第 5–8 小节
- **THEN** 其他轨道与第 1–4 小节音符保持不变，生成新的不可变 `.mid` 版本并记录与 `baseMidiId` 的来源关系；对越界音高、非法音名或跨群/他员私有 `baseMidiId` 明确拒绝且不写盘

### Requirement: 可选显式本机 FluidSynth WAV 试听渲染与移动端边界

宿主 SHALL 通过桌面独占 RPC `music.midi.setPreviewConfig` 保存可选的 `midi_preview`（`fluidsynthPath` 与 `soundfontPath`），仅在保存与执行 `music.midi.render(midiId)` 时校验磁盘文件存在性（启动 `Config::normalize` 不因文件缺失阻断配置加载），并以无 shell 子进程、30 秒超时与 `audio::probe` 校验将 `.mid` 渲染为私有 WAV。主程序 MUST NOT 打包、下载或自动探测 FluidSynth 或任何 SoundFont；`music.compose`、`music.midi.render`、`music.midi.setPreviewConfig` 不入 `check_mobile` 白名单（配对移动端返回 `-32601`），且移动端 `config.get` MUST 脱敏隐藏本机路径。

#### Scenario: 未配置 FluidSynth 时优雅降级

- **WHEN** 未配置 `midi_preview` 路径时发起 `music.compose(renderPreview: true)` 或 `music.midi.render(midiId)`
- **THEN** `music.compose` 正常产出标准 `.mid` 并附 `previewSkippedReason` 提示；`music.midi.render` 明确返回未配置原因，不扫描磁盘或网络下载任何引擎与音色库
