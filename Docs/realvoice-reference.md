# RealVoice 的本地音频分析思路

这是对 [dsh-realvoice 的固定版本 14ae3d3](https://github.com/fourzkw/dsh-realvoice/tree/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead) 的源码调研。下文引用的样本结果来自作者记录，未在 AliasAgent 运行该插件。产品方向见 [RoadMap](RoadMap.md) 和 [音乐分析设计](music-analysis.md)。

## 最值得借鉴的体验

用户把一段录像发到群里，问“击球声比画面早吗？”即使群成员只能读文字，程序也可以先找出短响，列出附近发生明显画面变化的时间。具备视觉能力的成员再看前后帧，确认变化是否来自击球。聊天里展示结论和能跳回原片的时间点。若只有声音峰值和画面变化，回答就停在这两项观察，不能把切镜当作击球。

RealVoice 把可核对的测量、分类候选、转写和可选的原声模型描述交给会话模型。支持图片的会话还能拿到抽帧。它的会话工具不会把原声交给 DeepSeek。这个边界对设计纯文本成员的能力很有用。[工具定义与返回内容](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/tools.js#L209-L240)

## 从声音找到原片

| 环节 | RealVoice 的做法 | 在 AliasAgent 中怎么用 |
|---|---|---|
| 本地测量 | [电平、稳定音调、短促峰值](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/media-evidence.js#L106-L203)有各自的检测窗口和时间分辨率 | 无模型时也能找停顿、比较音高和定位短响。把低电平、无人说话、没有音轨、尚未分析分开 |
| 声音检索 | [YAMNet 按样本检索，CLAP 按描述检索，CED 提供分类候选](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/tools/media/acoustics.py) | “再找几次这个提示音”和“哪里有掌声”共用时间轴。返回候选片段供回听，最相似的一段也可能没有目标声音 |
| 长录音 | [30 秒窗口重叠 3 秒](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/event-memory.js#L1-L9)，[保存已完成区间并支持恢复](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/media-archive.js) | 按实际需要分析片段或全曲。复用已计算部分，说明覆盖范围。跨窗口的同一事件合并，邻近的独立事件保留 |
| 声画对齐 | [围绕声音加密抽帧](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/media-motion.js)，用实际帧时间找前后画面 | 在既有视频概览和连续帧工具间增加按声定位。保留事件时间、前后帧时间和误差范围，纯文本成员也能引用原片 |
| 分歧处理 | [把测量与模型漏标、分类差异放到同一时间轴](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/media-scene.js#L110-L187) | 测到两个音调而模型只描述一个，保留两项测量。可按需重读小段，不自动调用收费模型裁决 |
| 配乐与对白 | [HTDemucs 分离人声和伴奏，按频带估计相互遮蔽](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/tools/media/music.py#L76-L133) | 先指出可能盖住对白的区间，允许对照原混音和分离音轨。分轨串音和频带竞争都不能单独证明听不清 |

语音场景还可以借鉴[逐句回听、保留原稿的校对、从字幕行发起配音](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/README.md)。这些能力可以后接，同一段音频无需先转录才能进行音乐分析。

## 哪些地方需要重新设计

1. **保留音乐原件。** [解码链路](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/media-codec.js#L98-L99)会生成 16 kHz 单声道分析副本。[分轨实现](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/tools/media/music.py#L76-L97)再将其升采样并复制到左右两路。这样无法恢复原有立体声和 8 kHz 以上的频率。语音引擎可以用这种副本，混音、声场、分轨和生成参考应从原件分别解码。
2. **节奏与曲式分开估计。** [节奏函数](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/tools/media/music.py#L9-L73)用起音间隔找周期，候选约为 60–200 BPM，能量与频谱变化给出段落变化候选。它能提示哪里发生变化，无法单凭这一点确认副歌、转调或曲风。慢曲、变速和无鼓片段要允许多解或无结果。
3. **避免固定间距吞掉细节。** 动态抽帧目标之间至少相隔 700 毫秒，密集鼓点或连击可能只选中一处。保留完整事件，合并重叠的读帧区间，按需放大。上下文不足时先给概览和覆盖范围，继续读取沿用原时间轴。
4. **让 Agent 直接表达目的。** 插件要求先查元数据，再组合多个操作和参数。[中文声音搜索](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/plugin/host/acoustics.js#L123-L140)依赖固定词表，细节可能丢失。由核心解析群附件、选择音轨和可用引擎。检索能力不足时保留原查询并说明范围，不能把“雨声中的远处钟声”悄悄缩成“雨声”。
5. **复用计算，隔离访问。** 以内容、音轨、分析参数和引擎版本识别可复用结果。读索引、点击回放、分轨导出和转交生成器都按当前成员重新检查原资源可见性。跨群参与者不能通过搜索发现无权读取的录音。不同群的讨论、校对和模型判断分别保存。

## 如何解读作者的结果

[作者的声画和音乐验收记录](https://github.com/fourzkw/dsh-realvoice/blob/14ae3d384fe7cb2def5f68bf4c62104e2fff1ead/REALVOICE-ACCEPTANCE.md#L74-L83)里，合成片段中的节拍被估为 120 BPM，重复提示音被检索到。一个 20 fps 样例中，提示音在 800 毫秒开始，亮块在 900 毫秒出现，动态抽帧保留了变化前后的画面。这些结果说明这套工具可以给出可核对的定位依据。作者同时记录了分轨泄漏，以及没有目标声音时仍能搜到弱匹配。它们没有给出真实复杂乐曲的识别率。

因此优先复用时间定位、分层记录与按需回听的思路。代码移植、模型权重和运行依赖另行评估，不把整个 DSH 工作台或其安装流程带进群聊。
