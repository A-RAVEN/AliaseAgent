## ADDED Requirements

### Requirement: 群成员卡片与顶栏统一归属后台作业/活跃步并展示清晰可见的工作状态

群成员卡片与群顶栏 SHALL 统一归属活跃模型步与在途后台作业成员，并以肉眼清晰可见的状态胶囊与高亮卡片表达工作状态。本要求明确细化并优先覆盖「web 组视图」与「并行组的可观察状态与界面」中关于成员卡运行态判定来源（原先仅依赖 `streamingMembers` / `runningMemberId` / `runningMemberIds`）、8px 绿点脉冲动画及 `sr-only` 隐藏文本的旧规定，以及顶栏反应指示仅读 `streamingMembers` / `runningMemberId` 的旧规定（不改动两项原有要求中的其余气泡、占用环、齿轮面板、抽屉与并行调度条款）。

1. **统一活动归属判定**：群成员卡片与成员视图运行态判定 SHALL 合并 `streamingMembers`、`runningSteps`、活跃链（`chain.status` 为 `running` 或 `queued`）的 `chain.runningMemberIds`、`group.runningMemberIds`（并行组）、`group.runningMemberId`（串行组回退）与未终态（`terminal !== true`）的 `backgroundJobs`。当某成员没有活跃模型回合但持有在途 `backgroundJobs`（如后台命令或后台视频作业）时，该成员卡与成员视图 MUST 仍判定为 `running`（`data-state="running"`、`data-activity="background"`），并展示对应的可见后台作业状态标签（如「后台命令中」/「后台视频中」/「后台作业中」），严禁全部成员卡显示为空闲而群顶栏却显示「正在处理…」。
2. **清晰可见且行高稳定的成员工作状态（替代呼吸点与隐藏文案）**：运行中的成员卡片 SHALL 通过高亮卡片边框与柔和底色（区分模型活跃态与后台作业态）以及**肉眼直接可见的旋转指示器 + 状态文字胶囊**呈现工作状态，MUST NOT 仅依赖 `8×8px` 呼吸点脉冲或把阶段文本隐藏在 `sr-only` 中；同时保留既有 `data-testid="member-status-<id>"`、`data-state` 与 `data-testid="member-streaming-<id>"` 的契约语义（空闲/未知态与运行态共用等高状态槽位，不渲染 `member-streaming-*`），确保状态切换期间成员卡行高、相邻行位置、占用环与设置按钮焦点完全稳定，且在窄屏抽屉与移动端不引发横向溢出。
3. **顶栏统一展示与点名汇总模型活跃及后台作业成员**：当链处于运行中或存在未终态活跃步/后台作业时，群顶栏状态指示（`data-testid="reaction-active"`）SHALL 以带旋转指示器的醒目胶囊展示（不改动「停止本轮」按钮既有禁用/显示判据），并点名汇总全部去重后的活跃模型成员（含 `memberPhases` 阶段）及在途后台作业成员（如「后台运行中 · 独立审查员（后台命令）」；与模型活跃成员并存时以「回复中 · …」一并列出），仅在确实没有任何活跃成员与后台作业归属的过渡间隙才回退为「正在处理…」；手机端两行顶栏次行保持不裁切、不溢出。
4. **减少动态效果降级清晰**：在 `@media (prefers-reduced-motion: reduce)` 下系统 SHALL 停止旋转动画，但成员卡高亮边框、底色与可见状态文字胶囊 MUST 继续清晰可见。

#### Scenario: 成员挂起等待后台命令期间成员卡与顶栏明确归属该成员

- **WHEN** 群处于 `busy=true` 且 `chain.status="running"`，`streamingMembers`、`runningSteps` 与 `runningMemberIds` 均为空，而 `backgroundJobs` 包含成员「独立审查员」的在途 `kind="command"` 后台命令
- **THEN** 「独立审查员」的成员卡片高亮显示 `data-state="running"`、`data-activity="background"` 与肉眼可见的「后台命令中」胶囊（非 `sr-only`），其余未参与成员保持空闲；群顶栏 `reaction-active` 显示「后台运行中 · 独立审查员（后台命令）」，不再出现全员空闲却笼统提示「正在处理…」

#### Scenario: 模型反应成员直接展示可见状态胶囊与高亮边框而非 8px 呼吸点

- **WHEN** 成员「甲」正在流式输出且阶段为「正在启动外部执行器…」，成员「乙」同时处于运行态且无自定义阶段
- **THEN** 两张成员卡均展示高亮边框与带旋转指示器的可见状态胶囊，`member-streaming-<甲>` 与 `member-streaming-<乙>` 均不带 `sr-only` 类名且分别显示「正在启动外部执行器…」与「正在反应…」；群顶栏 `reaction-active` 同时包含两位成员
