## REMOVED Requirements

### Requirement: 超时按毫秒计、有上限、终止整棵进程树

**Reason**: 超时不再杀进程。改为「grace 到点转后台 job」——长命令不死、agent 不死等（用户 2026-11-29 拍板；DSH pwsh 已验证「on expiry moves to background instead of being killed」）。
**Migration**: 见 ADDED「grace 超时转后台（不杀）」与 `background-jobs` 能力；旧 per-template `command_timeout_ms` / `command_max_timeout_ms` 迁移到全局 `command.grace_ms`（见 MODIFIED 配置条）。

## ADDED Requirements

### Requirement: grace 超时转后台（不杀）

`run_command` SHALL 先同步执行一个 **grace 期**：grace 期内进程退出 SHALL 返回正常同步结果（`exit_code` / `stdout` / `stderr` / spill 引用，快命令契约不变）；超过 grace 期 SHALL 把该进程 **detach 成后台 job 而非终止**，工具立即返回 `{job_id, status: "running", 部分输出, spill_ref}`，进程继续运行、输出继续流式落 spill。grace 判定精度 SHALL 是毫秒。grace SHALL 来自全局配置 `command.grace_ms`；`run_command` 的 input_schema SHALL NOT 含 `timeout_ms` 入参（agent 不传、不决定时机）。grace 期内 SHALL 流式吐输出（接 `subprocess::on_stdout_chunk`），让用户看见进度。后台 job 的查/停/列与完成通知见 `background-jobs` 能力。

#### Scenario: 快命令同步秒回
- **WHEN** 一条命令在 grace 期内跑完
- **THEN** 返回正常同步结果（exit_code / stdout / stderr / spill），不产生 job，契约与变更前一致

#### Scenario: 长命令转后台不杀
- **WHEN** 一条命令跑得比 grace 久
- **THEN** 工具在 grace 附近返回 `{job_id, status: "running", 部分输出, spill_ref}`，该进程在返回后 SHALL 仍在运行（按进程标识核对），不被终止

#### Scenario: 转后台带出已收集的输出
- **WHEN** 命令先写出一段可识别文本随后超过 grace
- **THEN** 返回的部分输出 SHALL 含那段文本，并带 job_id 与 spill 引用

#### Scenario: grace 毫秒精度
- **WHEN** grace 配成亚秒级（如 500 毫秒），命令必然跑得比它久
- **THEN** 转后台 SHALL 在 grace 附近发生，实测耗时落在秒级以下量级（不被截断成 0 或抬成整秒）

#### Scenario: agent 不传超时参数
- **WHEN** 检视 `run_command` 的 input_schema
- **THEN** 不含 `timeout_ms` 字段；grace 只由全局配置决定

### Requirement: grace 期内流式输出

`run_command` 在 grace 期同步执行时 SHALL 把 stdout/stderr 增量实时交付界面（接 `subprocess::on_stdout_chunk`），MUST NOT 憋到跑完才一次性显示。转后台后输出 SHALL 继续流式落 spill（见 `tool-output-spill`）。

#### Scenario: grace 内可见进度
- **WHEN** 一条命令在 grace 期内持续产出输出
- **THEN** 界面 SHALL 增量看到输出，而非等到命令结束才出现

## MODIFIED Requirements

### Requirement: 四个配置项与缺省值，每次调用随请求带到执行侧

命令工具的交付形状 SHALL 由全局配置决定：**grace 毫秒数 `command.grace_ms`**（顶层 `command` 块，全局用户总控；缺省 5000 ms，范围 1–600000 ms）与头尾预览长度 `spill.preview_chars`（顶层 `spill` 块下，缺省 1000，见 `tool-output-spill`）。grace SHALL 由核心读全局配置后随请求带到执行侧（执行侧不读配置文件）；请求里缺失或非法 SHALL 回落缺省。`run_command` SHALL NOT 接受 agent 传入的 `timeout_ms`。

- 旧 per-template `command_timeout_ms` / `command_max_timeout_ms` SHALL 视为**已废弃**：读到 SHALL 打一行告警并迁移/忽略（映射到全局 grace 或缺省），行为 SHALL NOT 再受 per-template 超时键控制。`command_max_output_chars` / `command_output_full_chars` 仍废弃（改用 `spill.preview_chars`）。
- 命令工具是否可用 SHALL NOT 依赖搜索服务或浏览器栈；Agent 实例生效配置含 `run_command` 时工具 SHALL 出现在请求工具定义里，模板未含时 SHALL NOT 出现。

#### Scenario: 没有配置项时用缺省值
- **WHEN** 配置里既没有 `command.grace_ms` 也没有 `spill.preview_chars`
- **THEN** 工具 SHALL 用各自缺省值工作（grace 缺省、preview_chars=1000）

#### Scenario: 非法值回落到缺省值
- **WHEN** `command.grace_ms` 或 `spill.preview_chars` 写成零、负数或文字
- **THEN** 非法值 SHALL 回落各自缺省，工具仍能执行命令

#### Scenario: grace 全局生效
- **WHEN** 把全局 `command.grace_ms` 改小再执行一条明显跑得比它久的命令
- **THEN** 该命令 SHALL 更早转后台（grace 真的走到执行侧，而非只被解析）

#### Scenario: 旧 per-template 超时键废弃
- **WHEN** 用户在 `agent_types.general` 段仍写 `command_timeout_ms` / `command_max_timeout_ms`
- **THEN** 解析 SHALL 打废弃告警并迁移/忽略，实际 grace SHALL 以全局 `command.grace_ms` 为准

#### Scenario: 模板未允许时不发送
- **WHEN** 一个 Agent 的实例生效配置不含 `run_command`
- **THEN** 该 Agent 的请求工具定义里 SHALL NOT 出现 `run_command`
### Requirement: 返回结构与退出码


同步结束或读取后台终态（无论命令自身是否以非零码结束）时，工具 SHALL 返回 `ok` 为真，并包含：`exit_code`（命令的退出码）、`stdout`、`stderr`、`timed_out`（本次是否因超时被终止）、`duration_ms`（实测耗时），以及截断字段。**非零退出码 SHALL NOT 被当作工具失败**：命令跑了、跑完了、退出码是几，都算工具成功执行。只有工具自身无法执行时才返回 `ok` 为假，错误文本 SHALL 是中文可读说明，SHALL NOT 是内部错误码或英文堆栈。标准输出与标准错误 SHALL 分开收集、分开返回，SHALL NOT 合并成一条。

#### Scenario: 非零退出码仍是成功执行

- **WHEN** 命令为 `exit 3`
- **THEN** 返回的 `ok` SHALL 为真、`exit_code` SHALL 为 3、`timed_out` SHALL 为假

#### Scenario: 标准输出与标准错误分开

- **WHEN** 命令为 `[Console]::Out.Write('o'); [Console]::Error.Write('e')`
- **THEN** 返回的 `stdout` SHALL 含 `o` 且不含 `e`，`stderr` SHALL 含 `e` 且不含 `o`

#### Scenario: 无法执行时返回可读的中文说明

- **WHEN** 工具自身无法起进程（例如解释器缺失）
- **THEN** 返回的 `ok` SHALL 为假，`error` SHALL 是中文可读说明；SHALL NOT 返回英文异常文本或内部编号


#### Scenario: 后台状态尚无退出码
- **WHEN** 作业仍在运行
- **THEN** 返回 job_id、running、输出预览与引用，不得虚构退出码。

### Requirement: 输出有界、只保留尾部、截断可见

每条流的**完整输出** SHALL 先写入 spill 文件（位置见 `tool-output-spill` 能力：`~/.aliasagent/spill/<上下文句柄的无损编码>/<6 位序号>-<流>.txt`，**每条流一个文件**，原子创建后流式追加，运行中只报告已写部分），写成功之后才决定返回什么。写盘失败时按 `tool-output-spill` 的「写盘失败必须可见」处理：不超过预览阈值的小输出仍 SHALL 直接内联全文。`run_command` 的 spill 键 SHALL 来自首参上下文句柄，不再来自请求里的 `spill_session` 字段。

- 全文长度 ≤ `preview_chars × 2` ⇒ 返回里 SHALL 内联**全文**；
- 全文长度 > `preview_chars × 2` ⇒ 返回里 SHALL 内联**头部前 `preview_chars` 个字符**与**尾部后 `preview_chars` 个字符**，中间段省略，并 SHALL 给出 spill 引用、总字节数、省略字节数。

`preview_chars` 默认 1000（用户 2026-10-25 决定），配置键为 `spill.preview_chars`。

**截断 SHALL NOT 静默发生**：返回里的截断字段 SHALL 标明哪条流被省略、原有字节数、省略了多少、以及引用。

`kToolResultElisionThreshold`（8000 字符）是通用截断的**触发阈值**，不是「任何配置下整段都装得下」的承诺。当 `preview_chars × 2` 小于该阈值时，拼好的正文 SHALL 不超过阈值；当它不小于阈值时，通用截断必然生效，此时 SHALL 只要求**引用与省略量出现在被保留下来的尾部区域**，不得落在被砍掉的中段。

引用行后面最多还会追加 `[timed out …]` 与 `[exit code: …]` 两类短标记，因此规范不写「引用是最后一行」，而写「引用位于尾部区域且通用截断后仍可见」。

> **2026-10-25 修改**：本条由 `spill-large-tool-output` 改写 —— 完整输出不再写系统临时目录，内存里保留的也不再只是尾部。以下是改写后的完整条文。本次仅把 spill 的归属键从会话改为上下文句柄。

#### Scenario: 超长输出头尾都保留并标出省略

- **WHEN** 一条命令写出的标准输出明显超过预览阈值，且开头标记与结尾标记可以区分
- **THEN** 返回的 `stdout` SHALL 同时含开头标记与结尾标记、SHALL NOT 含中间部分，截断字段 SHALL 给出原有字节数、省略字节数与 spill 引用

#### Scenario: 未超限时也落盘但内联全文

- **WHEN** 命令的输出不超过预览阈值
- **THEN** 截断字段 SHALL 为假、返回里 SHALL 内联全文，且该次调用 SHALL 仍然在 spill 目录里留下一个文件（写盘不因"输出小"而跳过）；系统临时目录下 SHALL NOT 新增文件

#### Scenario: 未触发通用截断时整段不超阈值

- **WHEN** `preview_chars × 2` 小于 `kToolResultElisionThreshold`，而命令同时写出远超预览阈值的标准输出与标准错误
- **THEN** 渲染给模型的整段结果 SHALL 不超过 `kToolResultElisionThreshold`，且 spill 引用与省略量 SHALL 留在结果里

#### Scenario: 触发通用截断后引用仍在尾部

- **WHEN** `preview_chars` 配成 4000，使拼好的正文超过 8000 字符并被通用截断
- **THEN** 允许整段超过 8000，但截断后的尾部 SHALL 含 spill 引用与省略量；其后即使再有 `[timed out …]` / `[exit code: …]` 行，也不得把它们连同引用一起砍掉

#### Scenario: spill 写不进去时如实说明

- **WHEN** spill 目录不可写、而命令输出超过预览阈值
- **THEN** 返回 SHALL 是 `ok:false` 并写明写盘失败原因，SHALL NOT 只返回尾部一段内容冒充完整结果

#### Scenario: 同一上下文并发也不覆盖 spill 文件

- **WHEN** 两个线程在同一句柄上同时执行两条都会产生长输出的命令
- **THEN** 两次调用 SHALL 使用不同序号、不同 spill 文件，且每个引用读回的内容 SHALL 与对应命令的完整输出一致

#### Scenario: 旧的两个配置键被废弃

- **WHEN** 用户的配置里仍写着 `command_max_output_chars` 或 `command_output_full_chars`
- **THEN** 产品 SHALL 读入这两个键并打一行"已废弃，改用 `spill.preview_chars`"的告警，SHALL NOT 静默忽略；行为 SHALL 以 `spill.preview_chars` 为准
