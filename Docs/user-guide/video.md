# 在群里读视频

在群输入区点视频按钮，选择本地 MP4。草稿按读取方式分组，能力有差异时才列出对应成员。文件带有音轨不代表模型能听到声音。发送前可以播放、拖动进度条或移除草稿。发送后，在原消息点封面即可重新播放。仅在本地核心预览、定位、取帧不会发消息或调用模型。

当前支持 Windows x64 核心上的单路 H.264 MP4。可以连续选择多个视频，按添加顺序一起发送。每个视频最多 32 MiB、10 分钟、18,000 帧、829 万像素。以先达到的限制为准。播放还取决于客户端解码支持。[解码组件说明](../video-decoder.md)

## 桌面粘贴路径

在 Windows 桌面输入区可直接粘贴 `你能看到这个视频吗E:/资料/演示 1.MP4`，也可以粘贴 `你能看到这个视频吗：“D:\素材\演示 01.mp4”`，或直接输入一个完整 MP4 路径。相对路径从当前群的工作区解析。群未指定目录时，正式版使用当前 Windows 用户目录，开发版使用数据目录下的 `workspace`。导入后检查提问和视频卡片，点击“仅发路径”可恢复原文，点移除会去掉视频。读取失败时可以重新选择或选择只发文字。发送的是当时导入的副本，之后改名或替换原文件不影响播放。原文中另行保留的路径会作为普通文字发出。

只对当前桌面输入区的一处明确本地路径自动导入。复杂正文、代码、网络地址、链接目录、其他设备和普通网页请用文件选择器。直接通过 CLI 发送文字不会触发桌面导入。

## 成员能看到什么

- **优先原生视频**。按生效 Provider 和完整模型 ID 读取目录的 `modalities.input`。声明 video 的普通网关模型使用 Messages 用户内容块。能随请求发出的原片取决于编码后的大小、正文和其他内容占用的请求空间，以及模型剩余的上下文。模板关闭收图不影响原生视频。超过限制时提示未提交的原片，可按权限选段或读帧。目录声明不保证上游接受编码。失败后不自动重发或换服务。
- **按需查看画面**。未声明、仅支持输出视频、声明不完整或接口不兼容时，成员先收到视频引用。默认情况下，成员可直接用已启用的工具查看本群可见图片、视频、拼图和连续帧。群策略可收紧这项权限。读取本机媒体路径或委托其他服务分析仍须领取任务。原生成员同样能用。外部桥仅在已支持收图的通道交付图片，单图通道逐页返回一帧。
- **仅元数据或视觉委托**。默认不委托。在 Provider 页面为不能看图的成员选择视觉模型后，允许将所选拼图或当前页画面、时间映射和分析问题发给该目标。裁剪时只附局部图。委托请求不带群历史、成员系统提示或工具。选“不委托”可关闭。受托模型需要可用的图片输入和上下文窗口。

可在模板里启用 `video_overview`、`read_video_frames` 和原生回看 `read_video`。成员只能读取当前群内有权看到的引用，知道另一个群的视频 ID 不会获得权限。新视频不会自动附带抽帧集。后续上下文保留引用，原生回看可指定时间范围。

## 用 CLI 检查未发送的草稿

以下 PowerShell 示例连接已运行的开发版。把路径改成自己的 MP4。以下读取均由核心本地执行。

```powershell
function Invoke-AliasVideoMethod($method, $params) {
  $reply = $params | ConvertTo-Json -Compress -Depth 8 | aliasagent --profile dev call $method
  if ($LASTEXITCODE -ne 0) { throw "$method 调用失败" }
  $reply | ConvertFrom-Json
}
$v = Invoke-AliasVideoMethod video.upload @{path='C:\Video\clip.mp4'}
$q = @{videoId=$v.videoId}
Invoke-AliasVideoMethod video.inspect $q
$o = Invoke-AliasVideoMethod video.overview ($q + @{max_frames=6})
[IO.File]::WriteAllBytes("$PWD\overview.jpg",[Convert]::FromBase64String($o.images[0]))
$s = $o.samples[0]
$player = @{target='video';id=$v.videoId}
Invoke-AliasVideoMethod workspace.show ($player + @{action='open'})
Invoke-AliasVideoMethod workspace.show ($player + @{action='seek';timeMs=$s.timeMs})
Invoke-AliasVideoMethod workspace.inspect $player
$range = $q + @{start_ms=$s.timeMs;end_ms=$s.untilMs;crop=@{x=0.1;y=0.3;width=0.8;height=0.4}}
$page = Invoke-AliasVideoMethod video.frames $range
$page.samples
[IO.File]::WriteAllBytes("$PWD\detail.jpg",[Convert]::FromBase64String($page.images[0]))
```

播放器还接受 `play`、`pause`、`close`。CLI 发起播放时静音，定位时暂停。用 `workspace.inspect` 核对 `matched`、`readyState`、`seeked`、`timeMs` 和 `failed`。关闭窗口中的播放器不会移除草稿。确认不再使用时调用 `Invoke-AliasVideoMethod video.remove $q`，原文件不变。

## 发送与追溯

| 操作 | 方法和参数 |
|---|---|
| 分块上传 | CLI 的 `video.upload` 可附 `groupId`。RPC 依次调用 `video.upload.begin`、`.part`、`.finish`，按返回的大小从第 0 块顺序上传。放弃时用 `.abort`。 |
| 取回原件 | `video.read` 传 `videoId`、字节偏移 `offset` 和 `length`，单次最多 524288 字节。按 `nextOffset` 续读直到 `eof`。 |
| 发送 | `group.send` 传 `groupId`、`videoIds` 数组和唯一 `clientSendId`。支持只发视频，点名规则沿用群设置。重试须保持顺序和内容不变。通过 `message.query` 读取消息的 `videoIds`。 |
| 查看能力 | `video.capability` 传 `groupId` 和 `memberId`。可核对目录声明、通道、工具和委托。`attachmentReaders` 列出当前群允许直接读取可见附件的工具，每次调用仍核验成员和附件。`inlineBytes` 是请求中尚未计入其他内容时的理论上限。 |
| 授权视觉委托 | 本机 `videoAnalysis.setDefault` 传 `{"target":{"provider_id":"…","model":"…"}}`，清空传 `{"target":null}`。通过 `config.get` 的 `video_analysis_default` 核对。 |
| 核对传输 | 私有工具卡显示提取、上传和失败情况。`context.usage.list` 按会话和成员查 `videoDeliveries`、`uploaded`、`stage` 和 `status`。委托使用独立的 `video_analysis` 记录。本机 `core.ping` 传 `{"activityCounts":true}` 可读当前消息和网关尝试总数。 |

概览默认取 12 个时间段的中点。可传 `max_frames` 调整，`dedupe:true` 合并相邻相同样本并保留格号映射。两格相同也可能漏掉中间一闪而过的提示。

精读按毫秒区间 `[start_ms,end_ms)` 返回独立 JPEG。默认逐帧保留重复画面，仅显式传 `fps` 才采样。裁剪坐标以校正方向后的画面左上角为原点，宽高和位置均按 0 到 1 的比例填写。用相同参数加上返回的 `cursor` 继续，直至游标为空。实际帧序和时间看 `samples`，取样时间看 `sampleMs`。游标在核心重启后失效。

画面工具不读声音、不做转写。一次拼图只占一张输入图的预留量。每次请求按剩余上下文和实际发送的媒体大小计算容量，已交付和释放的页面不占下一次请求的额度。缓存复用可节省解码，同一画面重复发送仍占本次请求容量。放不下一张图时保留原位置，可以缩小裁剪范围或稍后从同一游标继续。原生视频的上下文占用为本地预留，实际采样和音轨处理未知。上传回执只能说明请求已出站。

解码繁忙时会排队，可以停止等待。持续解码或输出媒体时会继续处理。损坏或没有进展的片段会报告原因。私有视频索引只在当前成员的本轮工作中保留，同一来源可供不同工具读取，每次都要有当前工具和文件读取权限。索引占满时可以在新一轮重新指定路径。

## 用 CLI 从原句导入

在 Windows 本机打开目标群的空输入区，用 `workspace.inspect` 读取 `groupComposer` 的草稿版本。显式调用 `group.draft.importVideo`，参数例如 `{"groupId":"群 ID","draftVersion":"版本","text":"你能看到这个视频吗E:/资料/演示 1.MP4"}`。这一步只读取原句中的本机绝对路径并添加草稿，不会发送消息。再次核对 `textLength`、`videoIds` 和 `playable`。切群或改稿后旧版本失效，已上传但无法绑定时不覆盖新稿。

## 从 CLI 绑定到当前输入区

1. 在调用端执行 `video.upload`，传入 `groupId` 和本地 `path`，记下返回的 `videoId`。
2. 调用 `workspace.inspect`，参数为 `{"target":"groupComposer","id":"群 ID"}`。核对 `matched`，取 `draftVersion`。`videoIds` 表示已有视频，`importing` 表示正在导入，`playable` 表示所有卡片均已加载视频元数据且没有播放错误。接口不回传正文或路径。
3. 调用 `group.draft.attachVideo`，例如 `{"groupId":"群 ID","draftVersion":"版本","videoId":"视频 ID","text":"片段.mp4","start":0,"end":6}`。范围使用 UTF-16，含起点、不含终点，带引号时应包含引号。长正文里也可指定独立一行的完整本地路径。已有正文时可以省略 `text`，提供时必须匹配。只有活动群本地草稿可以绑定，切群或编辑后需重新核对版本。
4. 同一方法使用新版号和视频 ID，传 `action` 为 `textOnly` 恢复原文或 `remove` 移除，不传范围和正文。此操作不向群发送消息。直接提交时用 `group.send` 自行传整理后的 `text` 和 `videoIds`。

## 让成员直接读本机文件

三个视频工具均接受 `video_id` 或 `path`，每次只传一种。优先读已发布附件。直接读路径时，成员还要有 `read_file` 和对应视频工具权限，并符合群工作授权。文件位置不受工作区边界限制。私下读取不会生成可交卷的视频附件。文件被替换后旧游标失效，重新从原路径开始即可。

## 群成员怎样看附件

发送视频后，成员可以按自己的看图或视频能力读取当前群中对自己可见的附件。群策略允许时，使用内置工具直接查看这类附件无需先领取任务。可用 `video.capability` 的 `attachmentReaders` 核对。读取本机文件路径、改用其他服务等操作仍受原有授权限制。若成员说无法查看，可在「查看过程」核对实际调用，再到成员视图看原因。只看到文件名或封面不能说明模型已看过指定时间的画面。

## 在群里查看生成进度

发出请求后，在原问题旁查看进度。服务支持取消时，可以直接请求取消。收到确认前，服务仍可能继续生成并计费。自动查询停止时，选择「继续查询」。取回失败时，选择「重新取回」。这两项只处理原视频。

成员分享后可在回复里播放。要核对提示词、作业事件或尚未分享的成品，展开原问题下的「查看过程」。找不到原问题时，在本机打开群设置里的「视频生成记录」。
