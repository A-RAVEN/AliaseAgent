# AliasAgent 工具与聊天界面验收记录

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。 历史材料保留原结论及限制，不作为新的取证指令。

2026-12-05 · Windows · 仓库现有 Web 构建、真实 原核心和根目录 sidecar.dll · 内置 HTTP 模型与外部 Codex app-server

**Codex 完成了任务，但对话记录很难用来核对它做了什么。** 一轮文件任务返回两行答案，附带九张独立工具卡。刚结束时答案在卡片上方；重新打开同一会话，答案到了九张卡下面。三次读文件的路径在卡片上一律显示「无输入」，用户无法分辨读了哪个文件。还有一个优先级更高的故障：刚开始生成就取消，两次都收到了确认，复测后同一会话仍然忙。建议先恢复会话的可用性，再修复记录和顺序、做按轮折叠。 [刚完成](tool-gui-evidence-2026-12-05/codex.png) · [同轮历史](tool-gui-evidence-2026-12-05/codex-history.png) · [展开读文件](tool-gui-evidence-2026-12-05/codex-detail.png)

## 可以复现的缺陷

| 影响 | 复现与实测 | 验收依据 |
| --- | --- | --- |
| 高 · 启动阶段取消后会话仍忙 | 在外部 Agent 首轮刚进入生成态、第一张工具卡出现前发 agent.cancel。两个新会话都返回 cancelled=true。首例约 180 秒后仍显示「正在生成」；另例约 30 秒后流式状态仍为 true，再发一句，核心返回 busy。未观察到工具执行。 | 回归时分别在进程启动、已建 turn、工具执行中取消；核对页面退出生成态、同一会话能接受下一条消息。具体阻塞位置尚未定位。[取消后原页面](tool-gui-evidence-2026-12-05/stop-after-wait.png) |
| 高 · Codex 工具卡丢参数 | 让 Codex 通过应用工具读 note.txt、写 result.txt、编辑并回读。文件实际变成 GREEN-271。三张读文件卡展开后输入都是空对象，临时库中九条工具中间记录的 input 也全部为空。内置 Agent 的同类卡能显示 path。 | 对带 path、edits 的调用，执行中、完成后和重开历史均能查到实际值；真正的无参调用才显示「无输入」。事件泵处理开始事件时有参数，历史写入器提供 recordToolStart，但这条分支只在结束时调用写入器。[事件泵](../lib/services/external/external_turn_events) · [历史写入器](../lib/services/external/external_history_writer) |
| 高 · 同一轮刷新前后顺序改变 | 1280 × 800 下，刚完成时是答案、九张卡、输入框；重开后是九张卡、答案、输入框。历史首卡顶部 y=215，末卡 y=535，答复 y=575。重开前后各九张，未观察到重复调用。 | 固定同一条真实 turn 的事件和历史，断言两条路径中正文与工具的相对位置一致，再覆盖上翻分页。[Web 聊天屏规范](../openspec/specs/web-chat-screen/spec.md) |
| 高 · 中文文件搜得到，直接读不到 | 工作区预置 UTF-8 文件「笔记.txt」，内容 BLUE-314。内置 Agent 的 glob_file 和 grep_file 正确返回中文，read_file 对「笔记.txt」和「./笔记.txt」均报文件不存在，list_dir 显示「??.txt」。同一文件用 Windows 短名能读出 BLUE-314。 | 建立中文名 → 列目录 → 搜索 → 原样回读的回归用例，逐步比较路径字符。此前报告的乱码出现在另一条测试路径，本次可直接定位到列目录与读取两步。[文件规范](../openspec/specs/basic-tools/spec.md) · [实测画面](tool-gui-evidence-2026-12-05/paths.png) |
| 中 · Codex 浏览器卡缺少「看页面」 | 在同一张本地表单，用两种 Agent 分别执行打开、填写、点击、读快照。两次均读回写入标记。内置 Agent 四张卡有四个预览入口，点开得到宽 1280 的实图；Codex 四张卡的入口数是零。 | 识别别名 mcp:aliasagent/browser_*，并用该外部实例实际使用的浏览器上下文取图。在同一表单分别核对两个模板的入口和画面。[内置预览](tool-gui-evidence-2026-12-05/localbr-panel.png) · [Codex 对照](tool-gui-evidence-2026-12-05/br-history.png) · [名称匹配](../web/src/browser/panel.ts) |
| 中 · Web 工具卡未呈现已有的结构化结果 | edit_file 将第二行 pear 改成 lime，实际文件和库中 hunks 都正确；展开只看到入参 JSON 和「第 2 行」成功文案。搜索记录的 resultSections 有标题和 URL，展开卡中实际链接数为零。 | 带 hunks 的编辑显示行号及加减行。搜索按来源列标题，URL 可点击。两例已有结构化数据，可直接用真实记录做 Web 回归。[编辑截图](tool-gui-evidence-2026-12-05/edit-detail.png) · [搜索截图](tool-gui-evidence-2026-12-05/net-detail.png) · [结果展示规范](../openspec/specs/tool-call-result-display/spec.md) |

## GUI 上不方便的地方

| 场景 | 用户看到什么 | 建议 |
| --- | --- | --- |
| 连续工具调用 | 九张折叠卡每张 24 px，行起点相隔 40 px。一轮过程占掉约 360 px，三条 read_file 也很难区分。 | 执行中保留一行「正在读取 result.txt · 已完成 6 次调用」。结束后正文下留「查看执行过程 · 9 次」，展开保持原顺序、失败状态和明细。用户正在检查某条时保留滚动位置。 |
| 工具失败与程序失败 | 同一轮中，exit 7 显示绿色「完成」，而无匹配的 edit_file 显示「失败」。要知道命令退出码，需要展开、越过两条各 0 字节的 spill 路径看到最后一行。 | 在标题标出「命令已退出 · 退出码 7」或「超时」，空输出省略引用；成功与否一眼可判。工具协议仍可分别表达调度状态和进程退出状态。[命令详情](tool-gui-evidence-2026-12-05/neg-detail.png) |
| 核对群成员工作 | 混合群的公开区只出现外部成员署名和 GREEN-271，交卷正确。打开这位成员的私有视图，两行均为「（私有过程：思考 / 工具调用）」，没有工具名或详情入口。 | 在选中成员的私有区显示「读取 result.txt」「提交群回复」等可展开行，沿用成员可见性规则，公开区保留结论。[成员视图](tool-gui-evidence-2026-12-05/group-private.png) |
| 等待时想叫停 | Codex 单聊运行时枚举页面可见按钮，有「发送」和「图片」，未找到停止入口。同一测试会话调用 agent.cancel，核心返回 cancelled=true。 | 在输入框旁提供「停止」并显示中断状态。区分用户已请求停止、模型实际结束两步。[运行中画面](tool-gui-evidence-2026-12-05/stop-running.png) |
| 展开后的信息密度 | Codex 的 read_file 结果外面还有 content、type、structuredContent、_meta 等传输字段。内置 read_image 的展开结果只有路径、尺寸和格式，用户核对图片内容还要另找文件。 | 文本先展示解包后的内容，原始协议放入二级详情；图片结果显示可放大的缩略图。优先露出影响下一步判断的信息。[读文件详情](tool-gui-evidence-2026-12-05/codex-detail.png) · [图片与长输出](tool-gui-evidence-2026-12-05/media.png) |

首次发送失败清空草稿、单群聊回车行为不同、空群提示先选发言人等基础操作问题与截图，见[上一轮单群聊体验记录](chat-ux-report-2026-12-05.md)。

## 工具覆盖

| 规格与入口 | 本轮验收结果 |
| --- | --- |
| [读文件、列目录](../openspec/specs/basic-tools/spec.md) · [写入与编辑](../openspec/specs/file-edit-tools/spec.md) · [搜索](../openspec/specs/file-search/spec.md) | Codex 通过应用桥调用 list_dir、read_file、write_file、edit_file、glob_file、grep_file。ASCII 路径的写、改、搜、读闭环通过，实盘核对 GREEN-271。内置 Agent 对不存在的替换目标给出失败，原文件仍为 RED-271。中文路径差异见上。 |
| [读图](../openspec/specs/image-read-tool/spec.md) · [时间](../openspec/specs/get-current-time-tool/spec.md) | 内置 Agent 用 read_image 识别 64 × 64 红色 PNG，回答与测试图片一致。两种运行时的 get_current_time 均返回日期、时间和 +08:00 偏移。 |
| [命令](../openspec/specs/command-tool/spec.md) · [大输出回读](../openspec/specs/tool-output-spill/spec.md) | run_command 输出 1 到 6000；随后 read_spill 从偏移 16000 取 80 字节，结果可读。非零退出码及空结果做了单独的 GUI 对照。 |
| [浏览器](../openspec/specs/browser-tool/spec.md) | 内置和 Codex 各自通过 browser_navigate、browser_type、browser_click、browser_snapshot 完成同一表单。内置预览打开及关闭成功。另跑真实 Bing 页面，导航、输入、快照成功，点击固定选择器 #search_icon 等待 30 秒超时；同一个工具在可控表单点击成功。 |
| [网页抓取](../openspec/specs/web-fetch/spec.md) · [网页搜索](../openspec/specs/web-search/spec.md) | 原配置未启用搜索，两个工具均未提供。在独立配置启用测试搜索后端，web_fetch 真实抓到 example.com 的标题 Example Domain；web_search 走真实工具链，后端用本机固定响应，核对标题、来源和卡片链接。未检验商业搜索服务的召回质量。 |
| [技能](../openspec/specs/skills/spec.md) · [MCP 客户端](../openspec/specs/mcp-client/spec.md) · [子 Agent](../openspec/specs/subagent-tool/spec.md) | 同一条内置对话依次加载测试技能、调用本地 stdio MCP 回显、查询时间、启动 general 子 Agent。三个不同标记 LIME-731、PEAR-752、RED-271 分别来自技能、MCP 和工作区，没有串用。HTTP MCP 分支另跑已有集成测试。 |
| [群聊交卷和路由](../openspec/specs/agent-group-chat/spec.md) | 混合群中点名 Codex，真实 read_file 后通过 group_react 公开交卷，结果和实盘相符。另跑内置群主 live，检查 group_route 选择成员和页面路由提示。 |

### 验证范围

测试使用现有模板与模型登录态，在独立数据库、临时文件工作区和本机端口运行。浏览器操作发生在仓库现有 Web 构建中。UI 对照使用同一套可控数据，外部模型真实运行；搜索供应商和 MCP 回显服务使用本地夹具。后台任务和 Agent 自助注册 MCP 仍在变更提案中，未按现有工具计入。

额外运行 17 个 旧核心 集成测试文件，首轮 70 项通过、13 项失败。12 个失败集中在 MCP 子进程启动：环境过滤留下 GIT_CONFIG_COUNT，却移除了配对的 KEY，旧界面框架 的 旧核心 包装脚本报错。另 1 项是并发负载下命令超时前未捕获 stdout。改为优先使用 SDK 的 旧核心.exe 并串行重跑相关 3 个文件，22 项全部通过。这些是测试环境与启动链的读数。仓库已有 Release 原生测试程序另外通过 123 个用例、3391 个断言；该程序早于当前根 DLL，故文件行为以上面的实机结果为准。

长历史分页的真实 Web 回归也通过：上翻前后最终行重复工具卡均为 0，距底都为 4960 px。该用例检验分页稳定性；本报告的顺序缺陷发生在本轮刚结束与重新打开之间。此次未逐家测试付费搜索服务、不同操作系统或原生 旧界面框架 的全部工具界面。

群主 live 全套用时 13 分 34 秒，最终有一项断言失败。前段观测到群主通过 group_route 点名，页面显示路由，第三段链状态为 completed。后段提示「这轮先别说话」时，群主确实点名了乙、丙，却用了 pass=false 并额外公开发言，生成了 seq=34；用例期望该字段为空。后续事故回放阶段未执行。这里记录的是一次真实模型偏离指令，证据不足以判为路由器错误。[失败断言](../integration_test/group_owner_live_support#L1134)

早期取消用例结束后，测试核心接受了优雅退出请求，但随后检查时测试端口仍在监听。本轮按已核对的测试核心 PID 收尾，并清除了隔离环境中的配置和登录态副本。尚未独立定位退出延迟是否由同一取消问题引起。
