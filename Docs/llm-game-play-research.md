# 大模型玩游戏调研

> **性质**：调研参考材料（同 `context-compression-reference.md` 一类），不是规范、不是待办。
> **日期**：2026-11-29。星标数、仓库现状以该日 GitHub 实查为准，会随时间漂移。
> **来源**：DSH 会话中的探索讨论 + GitHub API 实查（经 FastGithub）+ 公开论文。外部事实均附链接。

---

## 一、核心结论（三句话）

1. **慢的大模型从来不直接控制「即时」的那部分。** 所有可行方案都做时间尺度分层：LLM 只占最慢的决策层，即时反应由代码技能、反射规则、引擎/算法承担。
2. **没有「通用版 Voyager」。** 通用的是接口（游戏桥）或眼睛（截屏+键鼠），「怎么玩好」永远要按游戏付税：要么每游戏写桥（API 路线），要么模型硬看（视觉路线），要么边玩边攒（学习层路线）。
3. **Voyager 本体是 Minecraft 专用**，但它的三件套模式（技能库 + 自动课程 + 迭代纠错）是通用的，已被反复移植。

---

## 二、三条技术路线

| 路线 | 感知 | 动作 | 代表 | 优劣 |
|---|---|---|---|---|
| **视觉循环**（截图→操作） | 定时截屏喂多模态模型 | 模型输出键鼠指令，脚本模拟输入（SendInput/pyautogui） | Claude/Gemini 玩宝可梦直播、Cradle | 不需游戏配合、什么都能玩；慢、贵、可靠性差，即时制基本玩不动 |
| **游戏 API / 模组桥** | 读结构化游戏状态（坐标/背包/血量） | 调游戏 mod/脚本接口（Mineflayer、PySC2、ScriptHook） | Voyager、StarCraft II 智能体、dsh-mc-agent | 效果好、可玩即时制；每个游戏要写桥，桥是主要工作量 |
| **强化学习专用体** | 游戏内存/渲染特征 | 直接输出动作概率 | AlphaStar、Gato | 不是 LLM、反应最快；要训练、无开放世界常识、不可对话 |

视频里最常见的「AI 玩游戏」是第一条（直播效果直观）；效果最好的正经研究是第二条。

---

## 三、时间尺度分层：慢模型玩即时制的关键

```
决策层   LLM          秒~分钟级   「去挖铁」「先撤」「盖个房子」
              ↓ 输出高层意图（不是键鼠）
技能层   代码技能库    百毫秒级    mine() / craft() / kite() —— 预写好的行为
              ↓ 编译成动作序列
反射层   硬编码反应    十毫秒级    「苦力怕贴脸→先退开」不请示 LLM
              ↓
引擎层   游戏物理      毫秒级      寻路、碰撞、动画（Mineflayer/游戏引擎自己算）
```

实战四招（常混用）：

1. **动作抽象**——LLM 输出的最小单位是「意图」不是「按键」。说「撤退到安全点」，寻路和走位由代码完成。
2. **反射层兜底**——紧急情况不过 LLM。实例（dsh-mc-agent README 原文）：「苦力怕贴到 4 格**先退再叫**」——硬编码反射先退开，再叫醒 LLM 决策。等于脊髓反射 vs 大脑思考。
3. **降速或暂停**——回合制游戏天然低压（宝可梦直播能成的部分原因）；模拟器路线可主动降速或在决策点暂停。即时制网游没这待遇。
4. **异步思考**——LLM 想下一步时，角色执行上一个计划或停在安全状态。「思考时站桩」比「边想边乱动」安全。长动作切片返回（dsh-mc-agent 单次调用 ≤11 秒带进度），挨打带进度退出，不闷头挖到死。

---

## 四、Voyager 详解

**论文**：《Voyager: An Open-Ended Embodied Agent with Large Language Models》（2023，Guanzhi Wang 等，NVIDIA / Caltech / UT Austin 等）。GPT-4 黑盒调用、不微调。项目页 voyager.minedojo.org。

**三组件**（每个都在回答「慢模型怎么办」）：

| 组件 | 干什么 | 为什么慢模型也能用 |
|---|---|---|
| **技能库 Skill Library** | 学会的行为存成可执行 JS 函数，之后按名字调用 | 「反应」越来越快不是模型变快，是即时行为沉淀成了不需要模型在场的代码——越玩越强的原因 |
| **自动课程 Automatic Curriculum** | LLM 自己出下一道题（「有木镐了该挖石头」） | 一道题够执行很久，慢决策无碍 |
| **迭代提示 Iterative Prompting** | 执行报错/环境反馈（「你死了，死因：摔落」）回灌修正 | 慢在这是优点：每次失败都变成知识 |

**执行栈的真实分工**（回答「替代 AI 做即时反应的是什么」）：

| 层 | 实际技术 | 说明 |
|---|---|---|
| LLM 写的技能 | 普通 JS 异步函数 | `async mineIron(bot) {…}`——编排秒级动作顺序，本身就是游戏脚本 |
| 动作原语 | Mineflayer（Node.js 机器人框架） | tick 级事件循环：读世界、移动、挖掘、背包、实体跟踪 |
| 寻路 | mineflayer-pathfinder | **A\* 图搜索**——经典算法，不是学出来的 |
| 即时反应（原版） | 几乎没有 | 死了→死因回灌→改代码再来。**原版靠事后纠错，不靠当帧反应** |
| 即时反应（工程强化版） | 手写事件驱动规则 | mineflayer-pvp / auto-eat 等插件：血掉→吃、被围→走位，简单刺激-反应钩子 |

**为什么不用行为树**：行为树是「给 NPC 写决策逻辑」的工具，而这套系统里决策逻辑恰是 LLM 的本职；底层只剩执行需求（运动控制 + 少量安全反射），用不上决策树。塞一棵行为树等于在 LLM 旁边再养一个决策系统，两边打架。分层思想与经典机器人学（Brooks 包涵结构）一脉相承：底层反应式保生存，上层 deliberative 管目标。

**成绩**（论文摘要）：独特物品 3.3×、科技树里程碑解锁快至 15.3×（对比此前 SOTA：ReAct / Reflexion / AutoGPT）。

**局限**：实现绑死 Mineflayer 与 MC 技术树，技能代码换游戏全废；模式已被移植（如 [Odyssey](http://toolerific.ai/ai-tools/opensource/zju-vipa-Odyssey) 在 MC 内做得更系统，各类 SC2/Civ agent 同配方换桥）。

---

## 五、通用框架的两个家族

| 家族 | 代表 | 通用性来自 | 代价 |
|---|---|---|---|
| **环境接口 / 基准**（agent 自带） | Gymnasium 系、[BALROG](https://openreview.net/pdf/35b37f490670a7fbcbd3500720ae9ca23a44f468.pdf)（ICLR 2025）、[SmartPlay](https://openreview.net/pdf?id=h7obi6WSuK)、TextArena、CivRealm、PySC2 | 统一游戏接入协议，几十上百游戏即插 | 只解决「接入」不解决「会玩」 |
| **通用 computer-use agent** | [Cradle](https://icml.cc/virtual/2025/poster/46393)（ICML 2025）、Claude Computer Use、UI-TARS、OpenAI Operator、AppAgent 系 | 截屏+键鼠，任何有画面的游戏理论上都能玩 | 慢、贵、可靠性差 |

**Cradle 单独一提**：「截图→多模态模型→键鼠」通用循环真打通了《荒野大镖客 2》（走路/战斗/任务/商店），另演示星露谷等。它是视觉路线的天花板，也暴露其天花板：每个动作等模型看图想完，战斗靠预写行为模块救场——通用是通用，即时性仍靠分层偷回来。

**按游戏付税的谱系**：
- 想玩好某个游戏 → Voyager 路线：找/写桥（API、mod、内存读取）+ 三件套；桥是主要工作量，模式白拿。
- 想广撒网 → 视觉循环：Cradle 类框架，或自拼「截屏+输入模拟」+ 学习层。
- 想研究/评测 → 基准家族（BALROG / SmartPlay）。

---

## 六、DSH 插件生态实查（2026-11-29，GitHub API）

`dsh-plugin` 相关仓库 4 万+，游戏类数百。最对口：

| 插件 | 路线 | 干什么 | 星标 |
|---|---|---|---|
| [blueziii/dsh-mc-agent](https://github.com/blueziii/dsh-mc-agent) | API 桥（Voyager 式） | 41 个 `mc_*` 工具真玩 Minecraft：寻路/挖矿/合成/战斗放风筝/盖房/第一人称观察；Mineflayer 底座；「报成功要有证据」；踩坑档案记 151 个真 bug | 38 |
| [yuanstarstar/dsh-game-stack](https://github.com/yuanstarstar/dsh-game-stack) | 视觉循环+学习层 | 5 bundle：`coach_*` 抓帧/OCR/点键（眼睛和手）、`cv_*` 视觉实体包、`rules_*`/`flow_*`/`guard_*` 规则引擎+流程状态机+四道闸门+知识库、`live_*` 直播桥（弹幕/TTS）、`launcher_*` 启动器 | 52 |
| [Smalldy/godot-bridge](https://github.com/Smalldy/godot-bridge) | 引擎桥 | 启动并驱动运行中的 Godot 游戏 | 63 |
| [Yu-tao-Li/dsh-computer-use-win](https://github.com/Yu-tao-Li/dsh-computer-use-win) 等 | 通用桌面视觉循环 | 截屏→看图→鼠标键盘，不针对特定游戏（另有 LJL454、Anionex、momasiku/dsh-pilot、helloHub1212/dsh-windows-mcp 等变体） | 951 / 101 / 112 / 224 / 2900 |
| [luckui/dsh-game](https://github.com/luckui/dsh-game) | 规则游戏 | AI 玩狼人杀、心跳文学部 | 17 |

生态入口：[dsh-market](https://github.com/dsh-market/dsh-market)（插件市场）、[awesome-dsh-plugin](https://github.com/awesome-dsh-plugin/awesome-dsh-plugin)（策展清单）。安装形态：`pnpm add` + 加进 `dsh.profile.bundles`。

**dsh-mc-agent 值得抄的设计**（README 实读）：
- 长任务 ≤11 秒分片返回带进度（≈ AliasAgent 讨论的 grace 转后台思路）；
- 自主层默认 `ai-led`：只监测+叫醒（受伤/溺水/苦力怕贴脸/任务卡住），**不替你吃、捡、穿、跟随**（≈ 群聊默认沉默：只在该动时动）；
- 「报成功要有证据」：挖矿回读、击杀要有掉血记录、合成确认进背包（≈ 反幻觉验收）；
- 保命叫醒单独配额（挂机空转烧不掉）——资源隔离意识。

---

## 七、与 AliasAgent 的关联观察

- AliasAgent 现有件：`run_command`（全权限 shell）+ `read_image`（读图）+ 未来的 MCP 客户端。理论上拼「截屏→看图→模拟输入」视觉循环只需一个桥接脚本（截屏与 SendInput 都是 PowerShell 可达的）。没人封装成一键功能，纯视觉路线玩即时制也不可靠。
- 若认真做，优先**带 API 的游戏走桥接**（MC 最成熟，Mineflayer 生态现成；dsh-mc-agent 的设计可直接参考），视觉路线只作兜底。
- 分层思想对 AliasAgent 自身也有参考价值：LLM 决策 + 代码技能的「慢脑快手」，与「工具循环 + 预置工具」同构。

---

## 八、来源清单

- Voyager 论文（OpenReview）：https://openreview.net/pdf/eebd0404adc8d6bb139d32bcfade17b2bc1d8164.pdf
- Cradle（ICML 2025）：https://icml.cc/virtual/2025/poster/46393
- BALROG（ICLR 2025）：https://openreview.net/pdf/35b37f490670a7fbcbd3500720ae9ca23a44f468.pdf
- SmartPlay（OpenReview）：https://openreview.net/pdf?id=h7obi6WSuK
- Odyssey（MC 技能库）：http://toolerific.ai/ai-tools/opensource/zju-vipa-Odyssey
- DSH 插件：见第六节表格内链接（2026-11-29 经 FastGithub 走 GitHub API 实查，README 落盘 `%TEMP%\dsh-game-research\`）
