# music-transcription

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-b6f1d356590a8fc4.5210f9ff13ed71d0 没有明确和声

**调性与和弦按区间估计** · 主规格

- **WHEN** 只有单旋律、静音或几个解释接近
- **THEN** 展示音级依据和不确定范围，不凭单个音补全唯一和弦。可以回听原片

### S-4fa149f3034d148b.cdfed12af1ef99dc 同一乐句移调或校正

**音符草稿可校对和导出** · 主规格

- **WHEN** 对两段移调旋律进行比较，校正一个音再导出
- **THEN** 同时显示真实音高差与相对走向。可核对对应音符，导出采用选定版本，不覆盖原片或原始估计。CLI 可做相同操作

### S-3b52d1aa8669b5bb.14a7067acf542e34 用户想拿到校正后的谱面

**音符草稿可校对和导出** · 主规格

- **WHEN** 成员已获准并显式交付指定版本的 MIDI
- **THEN** 用户可直接下载该版本，无需操作音符编辑器。原始估计和校正仍可按权限追溯，未交付的其他版本保持私有

### S-26be3a7e037877ed.48c12b0d5dbdecc0 分轨可用或缺失

**可选声部和风格能力** · 主规格

- **WHEN** 读取声部或检索相近风格
- **THEN** 可用时按原声道处理，允许独立试听及授权导出。缺失时说明影响，保留本地音符与和声入口。不得直接比较不兼容向量、把串音断言为真实乐器或用文字补造音轨

### S-6269a230317cb910.cf2ce8c452e51382 相反极性的同一旋律

**声道抵消与真实休止可区分** · 主规格

- **WHEN** 同一旋律在局部或全部区间左右反相，或只存在于非首声道
- **THEN** 不得仅凭算术平均接近零判作休止。真正无能量的片段仍应标记为休止，不伪造音符

### S-01889039f46efdc8.bfc3aaa44daa5788 多轨结构化编曲输出有效 MIDI

**结构化多轨 MIDI 编曲与局部小节修订** · add-structured-midi-composition (ADDED)

- **WHEN** 用户经 CLI `music.compose` 或已获授权的群成员调用 `music_compose_midi` 提交包含旋律轨、和弦轨与通道 10 鼓轨的结构化乐谱
- **THEN** 模块生成可解析的 Format 1 `.mid` 文件并保存为发起方私有成品，返回准确的轨数、小节数、音符数与预计时长；仅经显式分享操作后才进入群公开消息供附件卡片查看与下载

### S-39ad2d1a2873ca62.51ce33e429474230 基于既有私有或公开 MIDI 局部修订指定小节

**结构化多轨 MIDI 编曲与局部小节修订** · add-structured-midi-composition (ADDED)

- **WHEN** 调用方提供本群有权访问或本人创建的未分享私有 `baseMidiId` 并指定仅替换某轨第 5–8 小节
- **THEN** 其他轨道与第 1–4 小节音符保持不变，生成新的不可变 `.mid` 版本并记录与 `baseMidiId` 的来源关系；对越界音高、非法音名或跨群/他员私有 `baseMidiId` 明确拒绝且不写盘

### S-e5508f989c58cb93.69f9ae45e3a10702 未配置 FluidSynth 时优雅降级

**可选显式本机 FluidSynth WAV 试听渲染与移动端边界** · add-structured-midi-composition (ADDED)

- **WHEN** 未配置 `midi_preview` 路径时发起 `music.compose(renderPreview: true)` 或 `music.midi.render(midiId)`
- **THEN** `music.compose` 正常产出标准 `.mid` 并附 `previewSkippedReason` 提示；`music.midi.render` 明确返回未配置原因，不扫描磁盘或网络下载任何引擎与音色库
