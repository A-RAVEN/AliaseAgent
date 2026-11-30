## MODIFIED Requirements

### Requirement: 消息分页加载（首屏尾锚 + 上翻更早）
聊天屏 SHALL 用 message.query 游标分页加载历史：**首屏锚定最新一页**（anchor=tail），上翻到顶用反向游标（prevCursor/beforeSeq）加载更早一页，加载更早页 SHALL 保持滚动位置不跳。MUST NOT 一次性把整条历史载入渲染。message.query 的尾锚与反向游标能力由 web-core-shim 分页能力的 additive 扩展提供（见该能力 MODIFIED delta）。**加载页 SHALL 以轮次为完整单位**：一个轮次 = 一条 user 消息 + 其后直到下一条 user 消息之前的 assistant 消息；一页的最早消息若落在某轮次中段（assistant），SHALL 继续加载更早页直到纳入该轮次的 user 消息（或已无更早），使任何轮次 MUST NOT 被切在已加载/未加载边界上。pageSize 是页大小下限而非硬切点（长轮次作为整体加载）。

#### Scenario: 首屏最新一页
- **WHEN** 打开一个会话
- **THEN** 首屏加载最新一页消息（anchor=tail，pageSize 由 UI 给定），用户直接看到最新回复，不全量载入、不从最旧页开场

#### Scenario: 上翻加载更早
- **WHEN** 用户上翻到顶且仍有更早消息
- **THEN** 用 prevCursor 加载更早一页并保持滚动位置不跳

#### Scenario: 轮次不被分页切开
- **WHEN** 一页的最早消息是某轮次的中间 assistant 消息（该轮次长于页大小）
- **THEN** 继续加载更早页直到该轮次的 user 消息被纳入，该轮次的中间消息与最终聚合消息同批可见

#### Scenario: 会话以 assistant 开头
- **WHEN** 补全轮次时一直加载到会话最早消息仍无 user 消息
- **THEN** 加载到无更早为止，不无限循环、不报错

### Requirement: 消息与工具轮渲染一致且不产生空气泡
web 聊天屏 SHALL 用统一渲染路径处理 live 事件与 history 加载，二者对同一消息形状 MUST 产生一致渲染。一致 SHALL 经归一/合并/去重达成：live 的 tool.call/tool.result 事件按 activity.id 合并进对应消息 toolCalls（name→toolName 归一、补 status/result），thinking 按 index 归一；最终消息聚合的整轮 toolCalls 与中间消息重叠 SHALL 去重（最终消息只渲染正文、不重复渲染聚合工具卡）。助手消息正文非空 SHALL 渲染 Markdown 气泡；其 toolCalls/thinking SHALL 内联渲染成卡片。**空正文工具轮消息（content 空、toolCalls 非空）MUST NOT 渲染成独立空气泡**，SHALL 按**每个 toolCall 一张单行折叠卡**渲染（多工具消息=多张卡，折叠态须能辨每个工具的存在，MUST NOT 一卡只露一个工具而略去其余无标记）。真回复 MUST 可见，不被工具轮空壳或重复卡淹没。**工具卡归属 SHALL 不随分页加载顺序漂移**：一个轮次完整加载后，工具卡渲染在其源中间消息处、最终聚合消息只渲染正文；上翻加载更早轮次 MUST NOT 改变已加载轮次的工具卡归属（不跳动、不清空）。**单消息轮**（轮次内仅一条 assistant 消息、无中间消息）的工具卡 SHALL 照常渲染，MUST NOT 被「最终消息只渲染正文」误跳过。

#### Scenario: 工具轮不产生空气泡
- **WHEN** 加载或收到一条 content 为空、toolCalls 非空的助手消息
- **THEN** 每个 toolCall 渲染成一张单行折叠卡（工具名+状态+输入摘要），不出现写着 ASSISTANT 却无内容的空气泡

#### Scenario: 多工具消息每工具可见
- **WHEN** 一条助手消息含多个 toolCalls
- **THEN** 折叠态每个工具各有一张单行卡（或带计数标记聚合卡），不略去其余工具而无标记

#### Scenario: 真回复可见且不重复
- **WHEN** 一轮含多次工具调用后产生最终文字回复
- **THEN** 最终回复渲染成 Markdown 气泡且可见，工具卡按 id 去重不渲染两遍

#### Scenario: live 与 history 一致
- **WHEN** 同一条助手消息分别经 live 事件（工具执行前原始形状+后续 tool.result）与 history 加载（富化形状）渲染
- **THEN** 经按 id 合并/归一后两者渲染形状一致，不出现 live 工具卡永停 executing 而 history 是 done 的分叉

#### Scenario: 工具卡归属不随上翻漂移
- **WHEN** 已加载某完整轮次（中间消息 + 最终聚合消息），再上翻加载更早轮次
- **THEN** 该轮次工具卡仍在源中间消息处、最终消息仍只渲染正文，不因更早页加载而跳动或清空

#### Scenario: 单消息轮工具不丢
- **WHEN** 一个轮次只有一条 assistant 消息（无中间消息，单步工具轮）
- **THEN** 该消息的工具卡照常渲染，不被「最终消息只渲染正文」误跳过

## ADDED Requirements

### Requirement: 群聊事件重载保留已加载消息窗口

群聊里由消息事件（`user.message` / `assistant.message` / `turn.completed` / `group.chain.completed`）触发的组数据重载，其**成功路径** SHALL 以合并方式更新消息窗口：保留用户已上翻加载的更早消息，按消息 id 更新已存在消息、追加新消息（与单聊 `restoreMessages` 同形语义）；MUST NOT 用最新一页整体替换已加载窗口（那会把用户已加载的历史收回「加载更早的消息」后面）。`groupEarlierCursor` SHALL 只在比当前已加载边界更早时前移，MUST NOT 因重拉最新页而后退。重载**失败**路径行为不变（保留已加载内容、只显示错误并清链/流式状态，group-chat-layout R.4 既有）。切换群聊的首屏加载不受本条影响（仍是替换为最新页）。

#### Scenario: 聊天进行中已加载历史不被收回

- **WHEN** 用户在群聊里上翻加载了更早的消息，随后群里来了新消息（任一消息事件触发重载且成功）
- **THEN** 已加载的更早消息仍在原处，新消息按 id 追加/更新，「加载更早的消息」入口位置不因重载而后退

#### Scenario: 重载游标只向前（更早）移动

- **WHEN** 已加载窗口的最早消息早于最新一页的最早消息，事件重载成功
- **THEN** `groupEarlierCursor` 保持指向已加载的最早边界，不后退到最新一页的边界

#### Scenario: 切群首屏仍是替换语义

- **WHEN** 用户切换到另一个群聊
- **THEN** 首屏加载最新一页并替换窗口（合并语义只适用于同群的事件重载，不适用于切群首屏）