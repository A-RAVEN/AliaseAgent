# 在群聊里听音频

用输入框旁的附件入口选 WAV、FLAC 或 MP3，或在 Windows 开发版粘贴本机路径。出现播放器后再发送。录音和视频共用附件入口，单个原件使用现有 32 MiB 媒体上传额度。遇到多个路径、格式不支持或解码失败时，可重新选文件。选择仅发文字会把路径文字一并发出。

播放条下展开「定位声音」，点击时间点回听。视频先打开播放器，可直接读音轨，无须拆文件。在多音轨文件里可选择音轨。非默认音轨用独立短片段试听。事件和相似度是按样本计算的候选，背景噪声和叠音都可能干扰测量。

可以问群成员“这一段什么时候开始有声音”“这声提示音还出现在哪些位置”。本地分析返回时间、音量、频率和声道等测量，文本成员也能使用。成员的对话模型会接收测量结果。模板若启用原声回听，且当前模型目录和接口均声明支持，成员可以按需把选段送给该模型。无需转发给其他音频模型。

## CLI

- 在配套 CLI 调用 `audio.import`，传入 `path` 和目标 `groupId`，保存返回的 `audioId`。它和同一原件的 `videoId` 通用。传给 `group.send` 的 `videoIds` 即可发送。只想放进草稿时使用[媒体草稿接口](video.md)。
- `audio.capabilities` 查询分析组件。查看成员可用工具时用 `video.capability`，传入群与成员 ID。模板的 `toolOverrides` 可分别覆盖 `audio_overview`、`read_audio_section` 和 `read_audio`，null 恢复继承。
- `audio.inspect` 可查原片与音轨，`audio.overview` 和 `audio.range` 接收 `audioId`、从零开始的 `track`、`startMs`、`endMs`。时间以原片毫秒计，包含起点、不含终点。用 `nextCursor` 作为同一区间的 `cursor` 继续看事件，用 `nextMs` 作为下一段起点。带 `matchStartMs` 和 `matchEndMs` 可在当前页内找相似声音。
- `audio.play` 在当前桌面定位同一原件。传 `action` 为 `seek` 并提供 `timeMs`。CLI 发起的播放静音，`workspace.inspect` 使用 `target=video` 和原件 ID 查询位置。`audio.preview` 提供选定音轨短段的 WAV 数据。
