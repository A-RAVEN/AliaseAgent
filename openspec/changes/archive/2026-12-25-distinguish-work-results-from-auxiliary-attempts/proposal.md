## Why

用户把工作交给群后，只需要看成果和真正没完成的部分。在[十人审计](../../../../Docs/audit-2026-12-25.md)里，七人交出报告却累计被拒收二十次，原因是系统把途中失败的辅助检索也当成了交付要求。

## What Changes

- 提交和确认都按本次工作约定的必要结果、实际完成的操作和未决影响判断。没有指定方式时，允许有依据的换法完成。辅助查询失败保留在过程里。
- 让发布侧和执行侧使用一致的目标身份。必要结果缺失、指定方式未满足、所有实质尝试均失败、同名不同对象或副作用未知时继续拦截。保留无需工具的文字工作。
- 告诉执行者缺哪项、怎样补，重复空交不制造新进展。用户无需逐项审批，群内保留已交付的报告和真实失败原因。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `agent-group-chat` 细化交付依据、恢复、拒收说明和工作状态聚合。

## Impact

涉及 Rust 工作回执、群内工具及调度、CLI 查询和 Web 过程展示。沿用[原验收 change](../../verify-group-work-before-completion/specs/agent-group-chat/spec.md)的关键失败拦截，独立增加规则，不改写其历史。错误派工目标的变更由[派工 change](../../reliable-group-work-dispatch/proposal.md)负责。使用唯一开发版、已有群和已授权网关核对真实交付，不要求用户新登录。
