## MODIFIED Requirements

### Requirement: 输出有界、只保留尾部、截断可见

每条流的**完整输出** SHALL 先写入 spill 文件（位置见 `tool-output-spill` 能力：`~/.aliasagent/spill/<上下文句柄的无损编码>/<6 位序号>-<流>.txt`，**每条流一个文件**，原子创建后流式追加，运行中只报告已写部分），写成功之后才决定返回什么。写盘失败时按 `tool-output-spill` 的「写盘失败必须可见」处理：不超过预览阈值的小输出仍 SHALL 直接内联全文。`run_command` 的 spill 键 SHALL 来自首参上下文句柄，不再来自请求里的 `spill_session` 字段。

- 全文长度 ≤ `preview_chars × 2` ⇒ 返回里 SHALL 内联**全文**；
- 全文长度 > `preview_chars × 2` ⇒ 返回里 SHALL 内联**头部前 `preview_chars` 个字符**与**尾部后 `preview_chars` 个字符**，中间段省略，并 SHALL 给出 spill 引用、总字节数、省略字节数。

`preview_chars` 默认 1000（用户 2026-10-25 决定），配置键为 `spill.preview_chars`。

**截断 SHALL NOT 静默发生**：返回里的截断字段 SHALL 标明哪条流被省略、原有字节数、省略了多少、以及引用。

宿主 SHALL 按实际容量投递或提供授权续读，保留两条流的引用、省略量和退出信息。

引用行后面最多还会追加 `[timed out …]` 与 `[exit code: …]` 两类短标记，因此规范不写「引用是最后一行」，而写「引用位于尾部区域且续读后仍可见」。

> **2026-10-25 修改**：本条由 `spill-large-tool-output` 改写 —— 完整输出不再写系统临时目录，内存里保留的也不再只是尾部。以下是改写后的完整条文。本次仅把 spill 的归属键从会话改为上下文句柄。

#### Scenario: 超长输出头尾都保留并标出省略

- **WHEN** 一条命令写出的标准输出明显超过预览阈值，且开头标记与结尾标记可以区分
- **THEN** 返回的 `stdout` SHALL 同时含开头标记与结尾标记、SHALL NOT 含中间部分，截断字段 SHALL 给出原有字节数、省略字节数与 spill 引用

#### Scenario: 未超限时也落盘但内联全文

- **WHEN** 命令的输出不超过预览阈值
- **THEN** 截断字段 SHALL 为假、返回里 SHALL 内联全文，且该次调用 SHALL 仍然在 spill 目录里留下一个文件（写盘不因"输出小"而跳过）；系统临时目录下 SHALL NOT 新增文件

#### Scenario: 双流预览

- **WHEN** 命令同时写出远超预览阈值的标准输出与标准错误
- **THEN** 渲染给模型的结果 SHALL 保留两条流的引用与省略量

#### Scenario: 触发续读后引用仍在尾部

- **WHEN** 单流预览长度设为 4000，拼好的正文超过 8000 字符
- **THEN** 能容纳时 SHALL 完整投递，容量不足时仍可取回引用、省略量与退出状态

#### Scenario: spill 写不进去时如实说明

- **WHEN** spill 目录不可写、而命令输出超过预览阈值
- **THEN** 返回 SHALL 是 `ok:false` 并写明写盘失败原因，SHALL NOT 只返回尾部一段内容冒充完整结果

#### Scenario: 同一上下文并发也不覆盖 spill 文件

- **WHEN** 两个线程在同一句柄上同时执行两条都会产生长输出的命令
- **THEN** 两次调用 SHALL 使用不同序号、不同 spill 文件，且每个引用读回的内容 SHALL 与对应命令的完整输出一致

#### Scenario: 旧的两个配置键被废弃

- **WHEN** 用户的配置里仍写着 `command_max_output_chars` 或 `command_output_full_chars`
- **THEN** 产品 SHALL 读入这两个键并打一行"已废弃，改用 `spill.preview_chars`"的告警，SHALL NOT 静默忽略；行为 SHALL 以 `spill.preview_chars` 为准
