# 音符与和声细读

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

基线 4e9b1fc。c_pre 和 c_blind 指出原群有两份 lead、同曲历史和声道混杂因素。单旋律不能证明和声。依据下列判据取证。

## 实验 v2

同一 dev 开发群，核对 1778 和 1781 的 lead.wav 同摘要，成员能读任一份均可。仅一次询问“请用本地音符分析工具，列出前面 lead.wav 的主要音符，按出现顺序写。”须有本轮实际音符工具读取正确引用。C E G E F A C A、等价唱名、简谱或 MIDI 顺序均可，不要求八度、时长或休止。只答对不证明调用，不据模型询问消歧指认产品故障。

CLI 独立判定 lead.wav 8 个主事件 MIDI 60 64 67 64 65 69 72 69。起点 i×500，终点起点加 420 毫秒，各允许 45 毫秒误差，须有实际正间隙。原件 1 秒 seeked 和实窗。原版与仅首音升一个半音的新版 MIDI 以独立解析按 PPQN 与 tempo 恢复秒，核对音序、间隙和时值，切回原版恢复。两原件 lead 和 variation 各取前 4000 ms，对照相对 +4,+3,−3,+1,+4,+3,−3 和整体 +2 半音，混有脉冲只说明候选，不以总分替代。quiet.wav 是未发送的已导入引用，须全段静音且无强报音符和调性。检查 music.parts 各能力不可用时不影响基础读谱，不认定真实分轨成功。

## 实施与证据

独立包 music-transcription + 宿主 feature + Web 音符面板。适配器按引擎登记，未随附任何分轨、分类、复调或相似风格模型。安装集为空，验证缺失与受控接口，未验证真实引擎质量。无生成服务。见 Docs/user-guide/audio.md。

本机 build/music-proposal-22 下保留证据。dspC.log 独立库 3 项。tC.log CLI 1 项、宿主 11 项。wC.log 原组件 25 项，新测试首次缺 jsdom，修正后 wC2.log 通过。bC.log 原地构建，C-id/exit.json、C2-id/exit.json 对应唯一开发版 dev。C-score.png、C-position.png/json 对应原声 1 秒定位，C-pair.json 两套音程完全一致并相差 +2，C0.mid/json 原版与 C1.mid/json 校正，C-reverted.json 恢复版本，独立读取 parseC.py、C-midi.log 以 tempo 映射核对，首音 60→61，时值 419.79 ms，间隙 80.21 ms。C-quiet.json 无音符或和声，C-parts.json 逐项提示不可用。

音频验收 · 本地听音与音乐分析 9b3b2b09-43e0-47e5-8a3c-285b60a2bf93。C-vid*.json 同名同摘要。1787–90 未完成，C-answer.json 和 C-missing.png，实际只查目录与群消息。授权音频投影确实缺文件名。c_pre、c_blind 复核同意只在补齐授权文件名后按 v2 原题原群重验一次，保留历史。tC2.log 覆盖授权和隐藏路径，hostC2.log 更新核心。C2-source.json 的真实上下文片段确认 lead.wav 映射，C2-answer.json、C2-chain.json、C2-chat.png 对应 1791–93。DeepSeek Flash 本轮确实对第一份调用 music_notes，音序、时值正确。历史里已提及工具和频率，不能推断独立选工具或唯一失败原因。答复把前轮问题归为自己看漏，实际有产品投影缺口。

## 独立后审修订

c_post 首轮发现可选注册未接至宿主、界面缺对应音符与选轨、校正拍点未接入、MIDI 尾休止缺失。新增可信静态 register / disable 入口，受控引擎回归走宿主读取候选和试听。补双源单独撤权与成员导出工作授权正反例。tC3.log 两项通过，测试第二份素材第一次未加到消息附件因而被正常拒绝，补齐测试素材绑定后 tC4.log 通过。noC.log 无可选特性构建和模板通过。dspC3.log 4 项，含校正拍点和完整曲终。wC3.log 校正和两侧音符、对照定位、独立选轨。hostC3 / wbC3 原地更新，C3-id/exit.json、C3-pair.png 真实界面。C3-0 / C3-1 / C3-undo.json 及 MIDI，parseC3.py 和 C3-midi.log 验得两个版本曲终均为 4000 ms，恢复源版本。C-position 仅证明原片定位，未主张听感。

c_post 逐项复核后确认阻断均已解决，批准按上述范围归档。
