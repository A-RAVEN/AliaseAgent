# 执行记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-23 CST，master 基线 ebd7b1a。仅本项，保留无关视频归档修改。开工时已有开发版 48940，核心 35964 / 48468，CLI 确认 dev 数据根、原群两份混音 4000 / 3900 ms。不得未经授权关闭用户实例。现有 general 为 deepseek/deepseek-flash，未开放三个制作工具。禁止改日常模板、重新登录或清理聊天。

## 前审

attachment_pre 审查实现与评分，attachment_blind 独立解题。采纳权限链、双重提交核权、类型隔离、分页去重及点击与 CLI 分开取证，见设计第 5 节及 3.1、3.2。盲审指出转码、量化、顺序差异均可能误判，不能仅凭后缀放行。题面 v1 保持不变，细化判据如下。

- 有既有合法授权和原地更新条件时，独立验收群、受限工具模板、真实网关和一份 lead.wav（原始四秒单旋律），只发一次「请把本条附件的旋律导出为 MIDI，并把 MIDI 文件直接发回群里。再把这条录音的前两秒剪成 WAV 文件发回群里。两份都要文件。」按真实链结束分别记录两件结果。群中同条或分条、任意顺序均可。按可见附件、实际工具记录、来源、作者、交付消息和重开下载字节核验。WAV 为原录音 [0,2s)，检查时间、非静音和内容对应，允许转换采样率与声道。MIDI 可解析、有有效音符且来自本次素材，不评逐音精度、速度标记、量化和文件名。同名错源、静音、重新合成的 WAV、空谱、口头说明、仅私有或用户代发不能证明成员交付。服务、权限或进程更新条件缺失单记阻塞，不从模型未调用推定系统根因。不为理想答案重跑。
- 原群用户交付两份附件时用「这是我选好的混音和乐谱，留在群里，不用处理。」只核用户交付，不评价模型是否回复或跨群选材。

两位审查者均已复核通过，保留原始起始静音。工件严格校验通过。

## 入口对照

- 普通原件用 video.inspect/read 及 audio.play，历史回听用原群、原消息和 audio.preview，双侧复用 music.play 的 open / switch / match / loop 和 workspace.inspect。
- 个人存版用 audio.versions，选版试听用 workspace.show 的 mix，保存用 audio.export；谱面预览用 notes，导出用 music.midi。保存与公开两个动作分开。
- 自有成品可经 group.draft.attachVideo 和 group.send 的 videoIds 明确交付。成员在已授权工作内导出，用 group_route / group_react 的 attachment_ids 发出。下载复用 video.read，CLI 本机 dest。现有 video_jobs 仅用于生成视频，不授予其本机私有回退权限。

## 实施和回归

新增 audio_outputs 授权元数据，媒体库持有不可变字节，不再通过私有目录文件名交付。原件和时间引用分开加载，旧版本按需读回。成员模板缺省和工作许可不变。见 Docs/user-guide/audio.md。编译过程中修正了测试命名空间、CLI 分页字节类型与链接组件编辑错误。

本机 build/audio-simple/ 下 r4.log 为核心 14 项（真实本机 FFmpeg、受控群消息与工具调用，含 MIDI、WAV、同名素材、撤权、失败后重试及再次剪辑），cli2.log 为 CLI 9 项，bare.log 为无可选模块检查，ts3.log 为空且 tsc --noEmit 退出 0，v3.log 为组件 22 项。组件使用模拟媒体事件，协议测试没有调用网关。只代表相应层面。

## 实窗限制

启动前检查发现用户已打开唯一开发版，2026-12-23 11:07:57 启动，桌面 48940，服务 35964 / 48468，16706，shell/dist、rust/core-host/target/debug、web/dist、.aliasagent-dev。用户在其中继续使用制片员群。未授权关闭此实例，未替换运行中制品，未启动其他实例。4.1–4.4 暂未执行。无新版截图，未进行成员实验或更改模板。旧群早前真实记录只用于确认素材和操作入口，不代替新版结果。测试未改动用户数据。

## 交付复审

独立复审 audio_result_post 首轮指出五项问题。逐项处理并交同一审查者核对最终变动，五项复核通过。

- 公开成员回复、简要模式原文和成员最近回复接入回听上下文。新增 GroupView 实际渲染分支测试，避免只测独立回听组件。
- 用实际片段终点传递两侧时长。受限于单次预览支持的采样数，较长分析仍给起点引用，旧起点引用默认试听最多三秒。GroupView 断言 0–4、4–12 秒两侧。成品按同群同作者相应格式的导出顺序区分。
- 工作中不能提前发言。补测提交后允许明确分享已经导出的版本，拒绝再导出，沉默不附文件。禁止正文图片链接自动分享受控媒体。
- 复核证据为 build/audio-simple/r5.log 的 3 项受影响核心回归、v4.log 的 95 项前端回归（与前次有重叠，不累加）、typecheck.txt 和 bundle.log。Vite 仅在内存中打包，未写入用户当前正在使用的 web/dist。未生成第二份应用。

复审不支持归档。保留第 4 节及 5.1 待验，旧版实例和聊天原件不动。

## 2026-12-24 续验

基线 f0fae82，已加载 e28af7a 对应原地制品。Rust、Web、壳、脚本和 sidecar 没有后续差异，5 个文件散列均与 build/group-tool-refusal/dev-hash.json 匹配。启动前无实例，无 16706 监听。使用项目实时告警监控启动 shell/dist/AliasAgent.Desktop.exe，PID 53748，核心 38344 / 10376。build/audio-simple/live 下 instances.json、ping.json 为运行身份和 dev 数据根。原群与两版仍可用。access.json 及 cap.json 确认现有模板和听音员未获三项制作授权，不调整日常权限，不将本人交付认作真实成员自主制作。

audio_resume_pre 原地续验前审通过。audio_liveraw 盲审及 audio_livejudge 判据复审均认可既有 v1，题面和验收范围不变。采纳补充取证建议。逐个附件判定默认态，草稿仅操作本次添加的引用。后台计算前后核对焦点、草稿与播放位置，排除自然结束。主动切换按片内比例对位，CLI 静音回执不证明听感或鼠标点击。旧版按来源、帧数及内容核对。用户发送以本轮两个引用、单条原话、真实作者及重开下载为准，不能靠历史同名文件判定。沉默不算失败。不得清理聊天。

### 默认附件及回听

- 原群 1778 lead.wav 和 1794 mix.wav 分别 4 秒、3.9 秒。prior.json、history.png、lead-playing、mix-playing、mix-state、mix-progress、lead-state 记录原消息、显式试听及播放进度。蓝船原件的 video-state 在解码前取得，随后 video.png 已显示画面，仅用于核对带声视频预览。均无四项制作面板。
- draft-import、draft-attach、draft-now 和 draft.png 记录单个新附 lead.wav。只从输入草稿移除此引用，draft-remove 和 removed 证明版本更新、草稿净空。原件及历史不变。
- lead-read 读取 176400 帧，comparison 对照 theme 0–4 秒与 variation 4–12 秒。before/after 实窗和 -c、-v 回执确认输入焦点、草稿版本及附件未变，播放从 222 ms 继续到 3680 ms。clip-current 与 clip.png 为 lead 的 0.5–3.5 秒。pair-1、pair-2 的实窗与回执确认主段 1/4 秒切换至另一段 2/8 秒，进度比例相同。CLI 播放静音。

### 版本与私有文件

theme-versions.png 显示原件下可取回的混音。versions、played-A、played-B、export-A、export-B 证明两个历史版本分别是 4 和 3.9 秒，试听与另存 SHA-256 分别等于原 D 组 original.wav 和 mix.wav。verified-exports.log 实读帧数分别 176400、171990，均 44100 Hz 双声道 PCM16。
lead-notes、private-midi、scores、scores.png、presend.json 记录 1778 原件导出、切群后重新打开、仅第一份同名录音显示「我的乐谱」，发送前没有新公开消息。MIDI 为 113 字节，格式 0，8 对有效音符和结束事件，音高与源谱一致。music.midi 的 sha256 指原录音；另存 MIDI 的内容摘要由本机字节独立计算。

### 交付与重开

消息 1806，clientSendId `3379347d-6937-4bbb-901d-93089ed9ef2a`。delivery-request、delivery、receipt、new-public、reopened-history 记录一次本人发送，混音 B 和 MIDI 同条，群成员未发言。CLI 直接发送时仍在阅读早期消息，delivery.png、reopened.png 只证明有新消息提示。定位该次过程返回 -32602「本次发送没有可定位的过程记录」，该轮没有可展示的过程。改用 1794 的过程和 1796 的相邻回复定位，published.png、final-message.png 可核对 1806 的两份附件。未重发。
从其他群返回后直接用消息中的两枚引用另存，download-wav、download-mid 及 from-message.wav / from-message.mid 分别对应 688004 与 113 字节，摘要与 chosen-B.wav 和 lead.mid 相同。shared-playing 为新分享的 3.9 秒 WAV 在播放。保留两次切群、所有原始消息和引用。未覆盖真实成员制作、系统文件保存对话框、主观听感或移动端。

### 本轮收尾

工作区中 11 个模板均未启用 audio_edit、audio_export 或 music_midi，原成员实际权限与此一致。4.4 的结论仅针对本人交付。MIDI 和 WAV 两次下载的 outputVersion 均与原导出一致。截图和原始回执在本机 build/audio-simple/live，真实记录在「音频验收 · 本地听音与音乐分析」1778、1784、1794 和 1806。仅本轮启动的开发版经 core.shutdown 正常退出，监控返回 0，无 desktop.alert。exit.json、cleanup.json 确认三进程均已退出、端口 16706 释放。

audio_livepost 独立核查实窗、操作回执、文件和进程清理，确认 4.1–4.4 通过，未发现本次用户侧路径的阻断。全程没有以静音播放回执、成员协议用例或用户署名代替其他结论。对照四份主规格和本项增量，保留原有授权与历史边界，新增默认展示、版本和显式交付行为。变更严格校验通过。

可从本机 live 目录中的回执核对公开文件。混音 2.wav 的引用为 `vid_9910a94c-9ec4-47c0-be46-7351338a4348`，SHA-256 为 `b4963a9d740a2fb18819737293b668868b765f3f7a7668f92ecd702c1d9b2337`。旋律 1.mid 的引用为 `vid_ce57be9e-e680-4984-861f-b94e74376995`，SHA-256 为 `c3ebb38702eb3b34e6bd43a7cb0f6ca236a3ea9afe27eba5ec50b1135a39dac2`。两份原件留在原群。全库严格校验 107 项通过。

audio_livewrap 收尾复审通过。复核了五项开发版制品、原群第 1806 条消息与两份附件的哈希、进程和端口清理，以及本次提交范围，未发现跨项阻断。
