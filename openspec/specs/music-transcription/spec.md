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

### Requirement: 声道抵消与真实休止可区分

读谱 SHALL 在多声道中保留有效声道的旋律证据，无法可靠判断时给出不确定性。

#### Scenario: 相反极性的同一旋律

- **WHEN** 同一旋律在局部或全部区间左右反相，或只存在于非首声道
- **THEN** 不得仅凭算术平均接近零判作休止。真正无能量的片段仍应标记为休止，不伪造音符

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
