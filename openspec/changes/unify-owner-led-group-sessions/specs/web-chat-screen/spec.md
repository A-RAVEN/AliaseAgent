## MODIFIED Requirements

### Requirement: 单聊输入区模板选择器与切换失败提示

本节单聊指只含一名有效成员的群。快捷切换 SHALL 操作唯一成员，在成员数量发生变化时重新校验。web 单聊输入区（`Composer`）SHALL 只在输入框同一区域渲染一个标为「模板」的下拉，与群聊的「请谁回复」共用圆角、边框与字号。桌面视觉高度为 `h-7`（28 CSS px）；手机每个选择器的实际可点击区域至少为 44 × 44 CSS px，与相邻输入框及发送按钮的命中区域分开。选择器 SHALL 显示当前会话的模板名（`session.agentType`）；候选 SHALL 来自 `template.list`；当前模板不在候选里时 SHALL 仍显示它并标注「（不在列表）」，MUST NOT 假装它不存在、MUST NOT 静默改成第一个候选。用户改选 SHALL 走应用壳层注入的回调发 `session.switchTemplate`（组件自己不连 WebSocket、不发 RPC）。

渲染口径：只有在**当前选中单聊**且候选模板非空、且注入了切换回调时才渲染；没有选中会话（空聊天屏）或候选为空时 MUST NOT 渲染空下拉。多人群主区不渲染本组件（群聊见 `agent-group-chat` 的「群聊不提供会话级模板选择器」）。下拉在网络未连接时 SHALL 禁用。

模板切换失败时 SHALL 在**输入区**显示「阶段 + 候选名」提示（`data-testid="switch-failure"`，文案含失败阶段与候选模板名，格式沿用 `formatSwitchFailure`），MUST NOT 只出现在会话侧栏、MUST NOT 只显示一句「切换失败」。提示 SHALL 与模板下拉在同一输入区区块内（可一起被定位），并在切换成功或开始下一次切换后消失。MUST NOT 因切换失败清空输入框草稿或已选图片。

#### Scenario: 单聊输入区有模板下拉且改选走 switchTemplate

- **WHEN** 用户打开一个单聊，在输入区的模板下拉里选另一个模板
- **THEN** 客户端发出 `session.switchTemplate {sessionId, templateName}`（payload 可逐字断言）；由核心更新唯一成员的模板，下拉显示新模板名；输入框里已输入的文字与已选图片保留，不因切换被清空

#### Scenario: 与群聊回复对象下拉同形态

- **WHEN** 分别测量单聊输入区的模板下拉与群聊发送区的 `speaker-select`
- **THEN** 桌面两者视觉高度均为 28 CSS px。手机分别点按两个选择器触控范围的边缘时，只打开当前选择器；触控范围至少为 44 × 44 CSS px。

#### Scenario: 空选中不渲染模板下拉

- **WHEN** 没有任何选中会话（空聊天屏）
- **THEN** 输入区内不存在模板下拉（`composer-template-select` 节点数为 0），不出现空下拉或只有标签没有选项的控件

#### Scenario: 当前模板不在候选里仍可见

- **WHEN** 一个会话的模板名不在 `template.list` 返回的候选里
- **THEN** 下拉仍显示该模板名并带「（不在列表）」标注，不静默显示第一个候选；用户可改选任一候选

#### Scenario: 切换失败提示在输入区

- **WHEN** 用户从输入区改选模板且核心返回可归因失败
- **THEN** 输入区内出现 `switch-failure` 提示，文字含失败阶段与候选模板名；会话侧栏里没有该提示；输入框草稿保留；旧模板名仍是下拉的选中值

#### Scenario: 断线时下拉禁用

- **WHEN** WebSocket 断开（连接状态不是 open）
- **THEN** 输入区的模板下拉禁用，点击/键盘都不能发起 `session.switchTemplate`

#### Scenario: 加入第二人后旧控件提交
- **WHEN** 邀请成功后收到过期的单人模板切换请求
- **THEN** 拒绝写入，保留原成员和草稿，展示多人群的回复对象和成员配置入口
