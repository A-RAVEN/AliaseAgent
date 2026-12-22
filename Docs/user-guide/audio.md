# 在群聊里听音频

用输入框旁的附件入口选 WAV、FLAC 或 MP3，或在 Windows 开发版粘贴本机路径。出现播放器后再发送。录音和视频共用附件入口，单个原件使用现有 32 MiB 媒体上传额度。遇到多个路径、格式不支持或解码失败时，可重新选文件。选择仅发文字会把路径文字一并发出。

播放条下展开「定位声音」，点击时间点回听。视频先打开播放器，可直接读音轨，无须拆文件。在多音轨文件里可选择音轨。非默认音轨用独立短片段试听。事件和相似度是按样本计算的候选，背景噪声和叠音都可能干扰测量。

可以问群成员“这一段什么时候开始有声音”“这声提示音还出现在哪些位置”。本地分析返回时间、音量、频率和声道等测量，文本成员也能使用。成员的对话模型会接收测量结果。模板若启用原声回听，且当前模型目录和接口均声明支持，成员可以按需把选段送给该模型。无需转发给其他音频模型。

## CLI

- 在配套 CLI 调用 `audio.import`，传入 `path` 和目标 `groupId`，保存返回的 `audioId`。它和同一原件的 `videoId` 通用。传给 `group.send` 的 `videoIds` 即可发送。只想放进草稿时使用[媒体草稿接口](video.md)。
- `audio.capabilities` 查询分析组件。查看成员可用工具时用 `video.capability`，传入群与成员 ID。模板的 `toolOverrides` 可分别覆盖 `audio_overview`、`read_audio_section` 和 `read_audio`，null 恢复继承。
- `audio.inspect` 可查原片与音轨，`audio.overview` 和 `audio.range` 接收 `audioId`、从零开始的 `track`、`startMs`、`endMs`。时间以原片毫秒计，包含起点、不含终点。用 `nextCursor` 作为同一区间的 `cursor` 继续看事件，用 `nextMs` 作为下一段起点。带 `matchStartMs` 和 `matchEndMs` 可在当前页内找相似声音。
- `audio.play` 在当前桌面定位同一原件。传 `action` 为 `seek` 并提供 `timeMs`。CLI 发起的播放静音，`workspace.inspect` 使用 `target=video` 和原件 ID 查询位置。`audio.preview` 提供选定音轨短段的 WAV 数据。

## 比较音乐

在附件下展开「分析音乐」，选择另一份音频即可比较。点乐句时间选段，再切到另一版，会保留在乐句里的相对位置。「匹配音量」只调低试听较响的一侧。循环两遍可以听接缝，原件不变。展开起音详情可以定位或用播放位置修正最近拍点。节拍、重复乐句和循环风险均为候选。

- 用 `music.overview` 看概览，`music.section` 选秒段（毫秒数）或使用从零起、含始不含末的 `startBeat` 和 `endBeat`。可以用 `beatsMs` 传校正拍点。长段按 `nextMs` 续读，`continueFromMs` 指向第一段起点。提交自定 `requestId` 后，同一调用者可用 `music.cancel` 带原件和请求号取消。
- `music.compare` 另传 `otherId`，可独立指定 `otherStartMs`、`otherEndMs`。比较结果分列原速、对齐与试听增益。示例为同一群两份附件。已授权成员使用 `music_overview`、`read_music_section` 和 `compare_music`。
- `music.play` 传 `audioId`、可选 `otherId` 和时间范围，`mode` 为 open，`timeMs` 为选段内初始位置。后续使用同一主引用发送 switch、match、loop 或 pause。用 `workspace.inspect` 查看主引用对应的实际试听来源、时间和已播放遍数。

## 读谱和导出

点击「查看音符」，点任一音符回听原声。「升半音」「降半音」创建校正版，可以逐步撤销。导出 MIDI 仅保存当前选段和所选版本。校正随面板保留，关闭前请先导出。和声与声部为候选，旋律以最突出的音高为准。混音里的鼓点、泛音可能造成漏检或多报。

- CLI 使用 `music.notes`，指定 `audioId`、可选 `startMs`、`endMs`、`track`。附加 `otherId` 比较相对音程与实际移调。按 `nextMs` 续读。用 `workspace.show` 指定 `target=video`、`action=notes`、`id` 看同一附件的乐谱。
- 用 `music.midi` 传相同范围、可选校正列表 `edits`（如 `[{"index":0,"midi":61}]`）和本机新文件 `dest`。省略校正即原版，换版本要换文件名。私有草稿不会自动发送。
- `music.parts` 列出可选引擎。有可用引擎时传 `kind`（stems、instruments、polyphony、style），分轨另传从零起的 `index` 和 `dest` 可另存 WAV。本构建未随附这些引擎权重。群中可用 `music_notes`、`music_parts`。成员的 `music_midi` 默认关闭，启用后仍需工作授权，只写资料目录中的 audio-exports。
