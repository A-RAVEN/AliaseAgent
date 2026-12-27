# 与已有变更的重叠及迁移

提案基线为 54ca393。实施时已逐项更新下表涉及的四个活跃 change 的六份增量，标注原条款版本与依据。主规格待归档时同步，不改写历史验收。原条件、修订理由和收口方法如下。不得用改写旧验收报告来消除失败。

| 原规格或在途增量 | 冲突与处理 |
|---|---|
| [任务授权主规格](../../specs/group-task-authorization/spec.md#L77) 和 [原派工增量](../reliable-group-work-dispatch/specs/group-task-authorization/spec.md) | 原来每项必须给独立验收说明，原增量又增加单项发布、邀请及整批原子性。本项以包含这些既有能力的完整版本为基础，删除新验收表，保留邀请、互斥和回执。 |
| [原派工错误指引](../reliable-group-work-dispatch/specs/tool-call-guidance/spec.md) | 旧目标字段修正提示只适用于旧资料。新入口只提示旧字段已移除，不继续教模型填写。混批发布仍拒绝，保留多项认领反馈，区分单次认领混用。 |
| [工作验收增量](../archive/2026-12-26-verify-group-work-before-completion/specs/agent-group-chat/spec.md) | 原文要求保留发布时固定的结构化交付要求。已存要求只作历史证据。撤销提交、确认、退回重开、未确认判失败和强制验收唤醒。按实际操作、原件与投递版本核对。E12 旧事例和原有验收结果不变。 |
| [MCP 工具选择增量](../fix-mcp-and-template-tool-selection/specs/mcp-client/spec.md) | 原文要求在派工时用 serviceName 和 path 指定连接及读取。仅保留旧任务关联，新派工目录不再提供这些验收字段。实际服务代次、连接、调用与文件读取回执继续核对。 |
| [成员注册增量](../archive/2026-12-26-fix-member-mcp-registration/specs/mcp-client/spec.md) | 保留真实注册、连接、发现、读取的不同状态。删除专用于发布时指定结果的填表指引，不动执行工具自己的必需参数和权限。 |
| [群聊](../../specs/agent-group-chat/spec.md) 与 [授权](../../specs/group-task-authorization/spec.md) | 替换每次发送结清和未领交回。群主完成或撤回才关闭。负责人主动放弃只解除认领。等待实际交付的义务和任务是否关闭分开。 |
| [单人群](../../specs/unified-group-sessions/spec.md)、[跨群](../../specs/cross-group-collaboration/spec.md)、[视频](../../specs/agent-video-generation/spec.md) | 单人直接执行不留正式任务。跨群汇报沿用已有事件，来源失效不关闭目标工作。视频等待释放发言权，保留执行占用。 |
| [CLI](../../specs/agent-management-cli/spec.md) 与 [工具指引](../../specs/tool-call-guidance/spec.md) | 按群查未结束工作和负责人，按发送查原历史。废弃动作没有写入别名。 |
| [运行时](../../specs/agent-runtime/spec.md) 与 [外部桥](../../specs/external-harness-agent/spec.md) | 认领保留，实际授权随本次执行结束。跨轮修改无需重复认领，旧工具调用仍应被拒。 |
| [派工增量](../reliable-group-work-dispatch/specs/agent-group-chat/spec.md) | 保留显式邀请与未接手的实际原因。取消催办、按发送结清、重开和强制验收。 |
| [用户文档](../../specs/user-documentation/spec.md) | 同步说明应急停止与完成、撤回、放弃的区别。 |

归档时再次对照主规格和仍活跃的增量。若旧增量尚未同步，在其对应工件标明被本项替代的具体字段与证据，消除相互矛盾的现行条款，保留旧文本修订记录。若已经同步，重新从最新主规格合并完整条款。归档前核对两个方向的覆盖，不能恢复旧任务表、丢失授权或把其他 change 当成已经验收。若同时修改过同一条款，逐段核对后再合并，不用旧全文覆盖新需求。
