# 在群聊里听音频

用输入框旁的附件入口选 WAV、FLAC 或 MP3，或在 Windows 开发版粘贴本机路径。出现播放器后再发送。录音和视频共用附件入口，单个原件使用现有 32 MiB 媒体上传额度。遇到多个路径、格式不支持或解码失败时，可重新选文件。选择仅发文字会把路径文字一并发出。

收到录音后，点播放即可。想找一处声音，可以直接在群里问。点回答里的时间引用，会在回答下方回听原片选段，多音轨视频也会保留引用指定的音轨。声音事件和相似度是测量候选，背景噪声和叠音可能干扰测量。

可以问群成员“这一段什么时候开始有声音”“这声提示音还出现在哪些位置”。本地分析返回时间、音量、频率和声道等测量，文本成员也能使用。成员的对话模型会接收测量结果。模板若启用原声回听，且当前模型目录和接口均声明支持，成员可以按需把选段送给该模型。无需转发给其他音频模型。

## CLI

- 在配套 CLI 调用 `audio.import`，传入 `path` 和目标 `groupId`，保存返回的 `audioId`。它和同一原件的 `videoId` 通用。传给 `group.send` 的 `videoIds` 即可发送。只想放进草稿时使用[媒体草稿接口](video.md)。
- `audio.capabilities` 查询分析组件。查看成员可用工具时用 `video.capability`，传入群与成员 ID。模板的 `toolOverrides` 可分别覆盖 `audio_overview`、`read_audio_section` 和 `read_audio`，null 恢复继承。
- `audio.inspect` 可查原片与音轨，`audio.overview` 和 `audio.range` 接收 `audioId`、从零开始的 `track`、`startMs`、`endMs`。时间以原片毫秒计，包含起点、不含终点。用 `nextCursor` 作为同一区间的 `cursor` 继续看事件，用 `nextMs` 作为下一段起点。带 `matchStartMs` 和 `matchEndMs` 可在当前页内找相似声音。
- `audio.play` 在当前桌面定位同一原件。传 `action` 为 `seek` 并提供 `timeMs`。CLI 发起的播放静音，`workspace.inspect` 使用 `target=video` 和原件 ID 查询位置。`audio.preview` 提供选定音轨短段的 WAV 数据。 用 `action=clip`、`track`、`startMs`、`endMs` 回听原音轨选段。

## 比较音乐

可以问“这两版副歌差在哪？请把两个片段都标出来”。回答里有两个有效回听引用时，点其中一个开始试听，再切换到另一侧的相对位置。可匹配试听音量或连续听两遍。原件不变。

- 用 `music.overview` 看概览，`music.section` 选秒段（毫秒数）或使用从零起、含始不含末的 `startBeat` 和 `endBeat`。可以用 `beatsMs` 传校正拍点。长段按 `nextMs` 续读，`continueFromMs` 指向第一段起点。提交自定 `requestId` 后，同一调用者可用 `music.cancel` 带原件和请求号取消。
- `music.compare` 另传 `otherId`，可独立指定 `otherStartMs`、`otherEndMs`。比较结果分列原速、对齐与试听增益。示例为同一群两份附件。已授权成员使用 `music_overview`、`read_music_section` 和 `compare_music`。
- `music.play` 传 `audioId`、可选 `otherId` 和时间范围，`mode` 为 open，`timeMs` 为选段内初始位置。后续使用同一主引用发送 switch、match、loop 或 pause。用 `workspace.inspect` 查看主引用对应的实际试听来源、时间和已播放遍数。

## 读谱和导出

可以说“把开头旋律做成 MIDI 发给我”，再让成员把指定的音升半音后发新版。各条交付分别保留。点「下载 MIDI」保存乐谱，用音乐软件打开。和声与声部为候选，混音中的鼓点和泛音可能造成漏检或多报。

- CLI 使用 `music.notes`，指定 `audioId`、可选 `startMs`、`endMs`、`track`。附加 `otherId` 比较相对音程与实际移调。按 `nextMs` 续读。用 `workspace.show` 指定 `target=video`、`action=notes`、`id` 看同一附件的乐谱。
- 用 `music.midi` 传相同范围、可选校正列表 `edits`（如 `[{"index":0,"midi":61}]`）和本机新文件 `dest`。省略校正即原版，换版本要换文件名。私有草稿不会自动发送。
- `music.parts` 列出可选引擎。有可用引擎时传 `kind`（stems、instruments、polyphony、style），分轨另传从零起的 `index` 和 `dest` 可另存 WAV。本构建未随附这些引擎权重。群中可用 `music_notes`、`music_parts`。成员的 `music_midi` 默认关闭，启用后仍需工作授权，先保存为私有成品。

## 结构化 MIDI 编曲

无需外部 Python 环境，可直接按「曲速、拍号、轨名、GM 乐器/通道 10 打击乐、小节拍点、音符或和弦、力度与踏板 CC」生成标准多轨 Format 1 `.mid`，并按轨与小节范围局部修订既有草稿。

- 本机 CLI 使用 `music.compose` 传入 `groupId`、`score`（或平铺顶层乐谱字段，以及可选 `baseMidiId`、`patchTracks`、`renderPreview`），生成不可变 `.mid` 私有成品返回 `attachmentId`；原创 `.mid` 无需原音频来源（`origins = []`），再次传入自己的未分享 `baseMidiId` 与 `patchTracks` 可只替换指定小节区间而保持其余小节不变。
- 若本机已自行安装 FluidSynth 与 `.sf2` 音色库，可通过桌面独占 RPC `music.midi.setPreviewConfig` 显式配置 `fluidsynthPath` 与 `soundfontPath`，再用 `music.midi.render`（或在 `music.compose` 中传 `renderPreview: true`）渲染试听 WAV；未配置时绝不自动扫描或下载引擎，`.mid` 编曲照常可用且 `renderPreview: true` 自动降级并返回 `previewSkippedReason` 说明原因。
- 群成员工具 `music_compose_midi` 默认关闭，需在模板中显式启用并在活跃群工作授权内调用；产出先保存为成员私有 `.mid`，只有成员在公开回复中显式附带 `attachment_ids` 后才对群成员可见并可下载。配对移动端仅支持只读查看与下载，拒绝调用写配置与编曲渲染 RPC。

## 剪辑与混音

直接说出要求，例如“保留第一版，把结尾淡出，再发一份 WAV”。收到成品后可以播放或下载。自己在本机存过版本的原件会出现「我的混音」。按时间、时长选择版本，循环试听可连续听三遍，下载只保存一遍。选择「加入草稿」后还需发送。若下载失败，确认来源仍可用，再换位置保存。

- CLI 用 `audio.edit` 传 `audioId`、`sources` 和 `plan`。来源逐一指定 `audioId, track, first, end`，起止为原片时间线采样帧，含首不含尾。第一份来源和主引用相同。剪辑轨对齐 `plan.clips`，每条可设 offset、gainDb、leftDb、rightDb、pan（-1 到 1）、fadeIn、fadeOut、bassDb、trebleDb、thresholdDb（超过阈值按 4 比 1 压缩）。`plan` 可选 rate、channels、crossfade、targetRmsDb。时间线偏移和淡化都以输出帧计，跨采样率在渲染时换算。默认沿用首轨的采样率，声道不一致需明确选单声道或立体声。目标响度为 RMS dBFS。
- `audio.versions` 列出同一主引用的版本，`audio.preview` 带 `version` 读回版本计划与 WAV，`nextOffset` 为下一页字节位置。自定义 `requestId` 可用 `audio.cancel` 中止渲染。修改计划时传旧版为 `parent`。用 `workspace.show` 传 `target=video`、`action=mix`、`id`、`version` 和 `mode=loop` 在桌面看循环预览，单次播放选 play。
- 本机 `audio.export` 传 `audioId, version, dest`，仅在新文件名保存，需文件系统支持硬链接。版本内为 PCM16 双声道或单声道 WAV，不能无损还原高位深原片，原片独立保留。看到削波提示可调低增益后再另存。单段解码按 96 MiB 浮点缓存、合计输入及混音缓冲分别按 256 MiB 保护，过大时缩短范围后重试。
- 成员只能通过 `audio_preview` 读自己的版本信息。`audio_edit` 和 `audio_export` 默认关闭，需单独启用和工作权限，导出生成私有成品，不可指定路径。

## 发回群里与下载

- 已获工作授权的成员用 `audio_export` 或 `music_midi` 导出后，将选定的 `attachmentId` 放入群回复的 `attachment_ids`。只有显式回复才公开。
- 本人用 `audio.export` 或 `music.midi` 从同一群已发布的素材导出，得到自己的 `attachmentId`。原件下的「我的乐谱」可取回本人未发送的 MIDI，CLI 用 `video.inspect` 传原件 `videoId` 和 `includeScores=true`。可把成品引用作为 `group.draft.attachVideo` 的 `videoId` 加入原群草稿，或用 `group.send` 的 `videoIds` 发送。重试沿用同一个 `clientSendId`。跨群混音仅能本地另存。
- 下载群里收到的成品，使用 `video.read`，传入对应的 `videoId` 和本机新文件 `dest`。按实际文件类型保存，不覆盖同名文件。
