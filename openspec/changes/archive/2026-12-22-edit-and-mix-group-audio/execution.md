# 本机剪辑与混音

基线 d04a210。本机唯一 dev，沿用“音频验收 · 本地听音与音乐分析” 9b3b2b09-43e0-47e5-8a3c-285b60a2bf93。源文件自制，见 Docs/audio-modules.md。原件 theme.wav vid_183b4f6f-dac2-4783-8ef4-0aaf657715e2，lead.wav vid_b78b3937-7665-40d4-9116-3cb25c1b2d2e，均为音轨 0。

## 实验 v2

A 版取 theme 前四秒 [0,176400)，44.1 kHz 双声道。B 版基于 A，不改底轨，叠加 lead 前两秒 [0,88200)，从 22050 帧起，叠加轨左增益 -6、右 -12 dB，淡入淡出各 4410 帧。不加均衡、声像、动态或归一化。交叉淡化长度 L=4410，线性淡入 i/(L-1)、淡出反向。旋转到 L 起，混合 [4410,171990) 后接尾与头重叠的 4410 帧，周期 171990。独立 Python 从两原件复算，PCM16 单样本允许 1 个量化单位，预览与导出须逐字节相同。一次实窗播放连续跨两次接缝，查实际时间进度与计数，静音自动播放不证明听感。B 导出后用不同内容 A 再导出到同一目标，必须明确拒绝、已存 B 不变、两版均可取回，换新名另存并核对 A，能重新试听 A。若新文件已存在则起用新文件名。失败保留证据，不能覆盖。

仅明确重新附加 B 版成品 WAV，核对回传摘要，在原群向原听音员一次询问“请用本地音频工具测量本条消息所附混音，告诉我时长（精确到 0.1 秒）和声道数。”核对本轮实际读取新附件的工具调用和结果，允许 3.9 秒、3900 ms 等价值和立体声、双声道。历史有其它近似附件，读错引用或只复述时长不算实测。只据此证明交付后成员能实际分析，不推断自动混音能力。工作许可正反例由协议覆盖。

d_pre 与 d_blind 指出同名素材、只重放一遍、冲突对象和答案取整的误判。明确冲突时不同内容 A 不得覆盖 mix.wav，另存 original.wav。B 版 mix.wav 是唯一交付。连续预览同版周期拼接三遍，实测时间大于 7800 ms。若成品本身不符，成员的回答仍按实际文件单独记录。工具日志缺失不推断模型缺陷。

d_pre、d_blind 已分别复核通过 v2。两素材均保留第 0 音轨的双声道，叠加淡化也使用上述线性定义。CLI 独立告知冲突与另存，GUI 不强制弹窗。

## 交付与实证

本机 build/music-proposal-22。独立 audio-edit 无音乐库依赖，dspD.log 两项覆盖变速率源、拼接、重叠、声像、淡化、均衡、动态、响度、削波和取消。tD.log CLI 1、主机 11 项通过，新增权限测试首次重复创建成员请求被拒，改用原请求的无授权副本后 tD2.log 通过，验证编辑、预览和另存权限、失败与取消、不同主体、撤权。wD.log 26 项包含同名来源、失败保留和跨缝计数。客户端入口与用法见 Docs/user-guide/audio.md。

bD.log 唯一原地开发版。D-id、D-exit，D-A/B-request、D-A/B.json 新建父子版本。D-current.png 播放可见，D-inspect-failure.log 记录首次状态查询失败，工作区拒收新增混音字段。补核心状态校验，tD3.log 正反例、hostD2.log 原地编译。D2-id、D2-exit 对应新核心和同一 dev 数据。复用已存 B，D2-first、D2-cross、D2-loop.png 证明同摘要实窗进度从 1143.009 至 8210.773 ms，周期 3900，已跨两次，静音不代表主观听感。

D-preview、D-export 与 preview.wav、mix.wav 一致，checkD.py、D-check.log 独立重算 343980 个 PCM 样本，最大误差 1，49 个存在舍入差。D-conflict.log/json 记录 CLI 拒绝 A 覆盖 B，退出 2，原件不变。D-versions.json、D-original.json、original.wav、D2-A.png 与 D2-play-A.json 恢复 A，通过回听 766.774 ms 及原片前四秒逐样本一致。D-import、D-send、D-chain、D-answer、D2-chat.png，原群 1794–1796 唯一成品 vid_b4d1f272-e4bb-4a75-acb6-bce88227b0ec 和 B 摘要一致。成员实际 audio_overview 工具 171990 帧 44100 Hz 立体声，回答 3.9 秒双声道。额外提醒可能少 100 ms，该长度系交叉淡化设计。未以真实模型自动编辑、感知音质或其它设备作为结论。

## 后审修订和跨项检查

d_post 首审核对实窗、原件、处理计划与真实工具，指出折叠时版本重读会覆盖调整、混音单侧撤权缺定向证据和跨项契约问题。保留未保存草稿，切版前要求用户保存或明确放弃，wD4.log 覆盖取消后重开与手动恢复。editOnly.log 无音乐包独立构建，tD4.log 同配置下 2 项通过，已验证两素材组成的版本撤回第二份后，重编、预览与导出均拒绝、单素材旧版仍可读。浏览器下载按钮及成员自主混音没有作实机声明。实窗凭 CLI 预览和完整导出文件核对。
扩大回归发现 CLI 的 music.cancel 漏 conditions 和 MusicPanel 的高度没走样式变量，分别见 allD.log 与 web-rest.log，已补帮助和等值的 60vh 变量。catalogD.log 与 wD4.log 通过，allD2.log 其余核心 377 通过、23 默认忽略，web-rest.log 其余 677 通过。

d_post 已复核整改与原始实证，同意按上述范围归档。finalD.log 原地构建后，FinalAudio-id、FinalAudio-history、FinalAudio-versions、FinalAudio-group.png、FinalAudio-exit 记录最终加载环境，1778–1796 共 19 条记录保留，两个混音版本均在。
