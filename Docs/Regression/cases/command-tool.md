# command-tool

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-6ea24c0d43d53a83.9a1129dc8e2be049 命令字符串整段到达 PowerShell，不被外层拆开

**命令以参数数组递进操作系统，外层不做第二层解析** · 主规格

- **WHEN** 工具收到命令字符串 `Write-Output 'a b | c > d'`
- **THEN** PowerShell 收到的 `-Command` 参数就是这一整段（含其中的空格、竖线与大于号），实际输出为 `a b | c > d`；若外层存在第二层解析，竖线与大于号会先被解释成管道与重定向，输出不可能等于这一整段

### S-f491c2afda346e90.c2834c2a458b62e9 起进程的 argv 形状可核

**命令以参数数组递进操作系统，外层不做第二层解析** · 主规格

- **WHEN** 检查工具起进程时构造的 argv
- **THEN** 它的前五项 SHALL 依次为 PowerShell 可执行文件、`-NoLogo`、`-NoProfile`、`-NonInteractive`、`-Command`，第六项 SHALL 是"编码前缀 + 命令字符串"拼成的**单个**字符串，数组长度 SHALL 为 6

### S-8b9434bcb5dd3f2e.1a73221ab4b6a255 命令字符串里带引号与结尾反斜杠时不改变命令

**命令以参数数组递进操作系统，外层不做第二层解析** · 主规格

- **WHEN** 命令字符串本身含单引号、双引号或以反斜杠结尾的片段
- **THEN** 真正被 PowerShell 执行的命令 SHALL 与调用方给的字符串逐字符相同（argv 形状的断言只能证明我们递出去的形状，因此这一条 SHALL 靠"命令的实际效果"来判定，例如让命令把收到的内容原样输出并与期望逐字符比对）

### S-3a50368a42e60191.bc8faba7ce91fd1d 本机没有 PowerShell 7 时落到 5.1

**方言固定为 PowerShell，可执行文件按固定顺序解析** · 主规格

- **WHEN** 三个 `pwsh.exe` 候选位置都不存在，而 `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe` 存在
- **THEN** 工具 SHALL 用该 5.1 可执行文件执行命令并返回其输出；调用方看到的是一份可用的结果，不是"解释器缺失"

### S-f46f41041d85e849.9f5e3227276fff9c 四处都不可用时报错而不是换解释器

**方言固定为 PowerShell，可执行文件按固定顺序解析** · 主规格

- **WHEN** 四个候选位置都不存在
- **THEN** 工具 SHALL 返回失败说明，指明找不到 PowerShell 以及找过哪些位置；SHALL NOT 改用 `cmd.exe`、`bash` 或其它解释器执行这条命令

### S-9937430bd2dc5e52.869f5ab7d5071580 中文输出不变成乱码

**文本输出钉成 UTF-8，颜色与翻页器被禁掉** · 主规格

- **WHEN** 命令为 `Write-Output '中文测试'`
- **THEN** 返回的 `stdout` SHALL 含有 `中文测试`；字节序列被按 UTF-8 解码后 SHALL 等于这五个汉字，SHALL NOT 出现替换字符或问号

### S-3a4ca0e260a928aa.167192ef000a9933 前缀不改变报错行号

**文本输出钉成 UTF-8，颜色与翻页器被禁掉** · 主规格

- **WHEN** 命令为三行，第二行故意写错
- **THEN** PowerShell 报告的出错行号 SHALL 仍是第 2 行（前缀接在第一行之后、不占独立行）

### S-43dfff6c51dadec9.a97402f0e6e19c24 颜色与翻页器被禁掉

**文本输出钉成 UTF-8，颜色与翻页器被禁掉** · 主规格

- **WHEN** 命令把 `NO_COLOR`、`PAGER`、`GIT_PAGER` 各打印一次
- **THEN** 三者 SHALL 分别等于 `1` / `cat` / `cat`

### S-a98e3651226d5903.7bb370892010f755 注入这三项不会把继承来的环境弄丢

**文本输出钉成 UTF-8，颜色与翻页器被禁掉** · 主规格

- **WHEN** 命令报告自己的环境里是否有 `PATH`，以及能否按名字找到 `git` 或 `python` 这类真实命令
- **THEN** `PATH` SHALL 仍然存在（与调用方进程的 `PATH` 同量级），且这些命令 SHALL 仍能按名字解析到 —— 注入实现若把整个环境块替换成"只有注入项的一块"，这一条 SHALL 失败

### S-0375d745d9217b9a.d044fe1e25d6e4b4 cd 不跨调用生效

**一次调用一个进程、不保留状态，工作目录由参数决定** · 主规格

- **WHEN** 先执行 `cd C:\`，再在下一次调用里执行 `Get-Location`
- **THEN** 第二次调用报告的当前目录 SHALL 仍是工作区（不是 `C:\`），证明两次调用之间没有共享状态

### S-3dabb09463ff5432.b9db805115ab656b workdir 决定本次的工作目录

**一次调用一个进程、不保留状态，工作目录由参数决定** · 主规格

- **WHEN** 调用时给出 `workdir` 指向工作区内的一个子目录，命令为 `Get-Location`
- **THEN** 报告的当前目录 SHALL 是该子目录；若实现忽略了 `workdir`、或无论传什么都拒绝，这一条 SHALL 失败

### S-d87a53a6bddc7918.97b01f0e6b31d39d 工作区之外的工作目录被拒绝

**一次调用一个进程、不保留状态，工作目录由参数决定** · 主规格

- **WHEN** `workdir` 解析后落在当前工作区之外
- **THEN** 工具 SHALL 返回失败说明，指明该目录不被允许，且 SHALL NOT 执行这条命令

### S-638d95a8de982de0.02701172d2fbeba7 非零退出码仍是成功执行

**返回结构与退出码** · 主规格

- **WHEN** 命令为 `exit 3`
- **THEN** 返回的 `ok` SHALL 为真、`exit_code` SHALL 为 3、`timed_out` SHALL 为假

### S-1e565fe6267f0648.699b9d4563e24907 标准输出与标准错误分开

**返回结构与退出码** · 主规格

- **WHEN** 命令为 `[Console]::Out.Write('o'); [Console]::Error.Write('e')`
- **THEN** 返回的 `stdout` SHALL 含 `o` 且不含 `e`，`stderr` SHALL 含 `e` 且不含 `o`

### S-d42016476181f85b.4b39632c7fd4f5bd 无法执行时返回可读的中文说明

**返回结构与退出码** · 主规格

- **WHEN** 工具自身无法起进程（例如解释器缺失）
- **THEN** 返回的 `ok` SHALL 为假，`error` SHALL 是中文可读说明；SHALL NOT 返回英文异常文本或内部编号

### S-68be1e4f4a35e02e.f30f2c639d26ccae 后台状态尚无退出码

**返回结构与退出码** · 主规格

- **WHEN** 作业仍在运行
- **THEN** 返回 job_id、running、输出预览与引用，不得虚构退出码。

### S-565199f61663e8e3.47c6fbf659acacab 超长输出头尾都保留并标出省略

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** 一条命令写出的标准输出明显超过预览阈值，且开头标记与结尾标记可以区分
- **THEN** 返回的 `stdout` SHALL 同时含开头标记与结尾标记、SHALL NOT 含中间部分，截断字段 SHALL 给出原有字节数、省略字节数与 spill 引用

### S-8a13ba00d9ed314b.0927203133ec64c1 未超限时也落盘但内联全文

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** 命令的输出不超过预览阈值
- **THEN** 截断字段 SHALL 为假、返回里 SHALL 内联全文，且该次调用 SHALL 仍然在 spill 目录里留下一个文件（写盘不因"输出小"而跳过）；系统临时目录下 SHALL NOT 新增文件

### S-4452bea0fa64b26c.699509a32b326e37 双流预览

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** 命令同时写出远超预览阈值的标准输出与标准错误
- **THEN** 渲染给模型的结果 SHALL 保留两条流的引用与省略量

### S-8c472666c19763ba.4c43aa25e1484c88 触发续读后引用仍在尾部

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** 单流预览长度设为 4000，拼好的正文超过 8000 字符
- **THEN** 能容纳时 SHALL 完整投递，容量不足时仍可取回引用、省略量与退出状态

### S-55d3f6f68e28afdb.1b59461c0a805e68 spill 写不进去时如实说明

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** spill 目录不可写、而命令输出超过预览阈值
- **THEN** 返回 SHALL 是 `ok:false` 并写明写盘失败原因，SHALL NOT 只返回尾部一段内容冒充完整结果

### S-d9ee5df969bb32f4.ca709d41bde97797 同一上下文并发也不覆盖 spill 文件

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** 两个线程在同一句柄上同时执行两条都会产生长输出的命令
- **THEN** 两次调用 SHALL 使用不同序号、不同 spill 文件，且每个引用读回的内容 SHALL 与对应命令的完整输出一致

### S-62bda5be30e1d93e.117d5ed3a54bd58d 旧的两个配置键被废弃

**输出有界、只保留尾部、截断可见** · 主规格

- **WHEN** 用户的配置里仍写着 `command_max_output_chars` 或 `command_output_full_chars`
- **THEN** 产品 SHALL 读入这两个键并打一行"已废弃，改用 `spill.preview_chars`"的告警，SHALL NOT 静默忽略；行为 SHALL 以 `spill.preview_chars` 为准

### S-6178adbbe1457558.7b30def7b17ef440 没有配置项时用缺省值

**四个配置项与缺省值，每次调用随请求带到执行侧** · 主规格

- **WHEN** 配置里既没有 `command.grace_ms` 也没有 `spill.preview_chars`
- **THEN** 工具 SHALL 用各自缺省值工作（grace 缺省、preview_chars=1000）

### S-49e72ecd3f6de148.7f8b36829b0e2903 非法值回落到缺省值

**四个配置项与缺省值，每次调用随请求带到执行侧** · 主规格

- **WHEN** `command.grace_ms` 或 `spill.preview_chars` 写成零、负数或文字
- **THEN** 非法值 SHALL 回落各自缺省，工具仍能执行命令

### S-775a29b66ef9f2ae.544ad8e0f3cfbb42 grace 全局生效

**四个配置项与缺省值，每次调用随请求带到执行侧** · 主规格

- **WHEN** 把全局 `command.grace_ms` 改小再执行一条明显跑得比它久的命令
- **THEN** 该命令 SHALL 更早转后台（grace 真的走到执行侧，而非只被解析）

### S-8fcd7b1fb19ecbf7.dee09bb794ba7b83 旧 per-template 超时键废弃

**四个配置项与缺省值，每次调用随请求带到执行侧** · 主规格

- **WHEN** 用户在 `agent_types.general` 段仍写 `command_timeout_ms` / `command_max_timeout_ms`
- **THEN** 解析 SHALL 打废弃告警并迁移/忽略，实际 grace SHALL 以全局 `command.grace_ms` 为准

### S-f79de6a1bd9065b0.ce764ea95f633064 模板未允许时不发送

**四个配置项与缺省值，每次调用随请求带到执行侧** · 主规格

- **WHEN** 一个 Agent 的实例生效配置不含 `run_command`
- **THEN** 该 Agent 的请求工具定义里 SHALL NOT 出现 `run_command`

### S-9292718446129394.076bde28b1b5becc 快命令同步秒回

**grace 超时转后台（不杀）** · 主规格

- **WHEN** 一条命令在 grace 期内跑完
- **THEN** 返回正常同步结果（exit_code / stdout / stderr / spill），不产生 job，契约与变更前一致

### S-de8b0fa00818478b.9b984b44a6888b15 长命令转后台不杀

**grace 超时转后台（不杀）** · 主规格

- **WHEN** 一条命令跑得比 grace 久
- **THEN** 工具在 grace 附近返回 `{job_id, status: "running", 部分输出, spill_ref}`，该进程在返回后 SHALL 仍在运行（按进程标识核对），不被终止

### S-d07f253a9cce4188.48e2ef5aef3d9bef 转后台带出已收集的输出

**grace 超时转后台（不杀）** · 主规格

- **WHEN** 命令先写出一段可识别文本随后超过 grace
- **THEN** 返回的部分输出 SHALL 含那段文本，并带 job_id 与 spill 引用

### S-20d429e6f39a3ff9.ae2d289abe47a46f grace 毫秒精度

**grace 超时转后台（不杀）** · 主规格

- **WHEN** grace 配成亚秒级（如 500 毫秒），命令必然跑得比它久
- **THEN** 转后台 SHALL 在 grace 附近发生，实测耗时落在秒级以下量级（不被截断成 0 或抬成整秒）

### S-b98e6f001915d9b0.7b36a27e510f2b75 agent 不传超时参数

**grace 超时转后台（不杀）** · 主规格

- **WHEN** 检视 `run_command` 的 input_schema
- **THEN** 不含 `timeout_ms` 字段；grace 只由全局配置决定

### S-b61fe2a172f919d1.3115e30cc1b12216 grace 内可见进度

**grace 期内流式输出** · 主规格

- **WHEN** 一条命令在 grace 期内持续产出输出
- **THEN** 界面 SHALL 增量看到输出，而非等到命令结束才出现

### S-3b55bd0c6504f2a5.7b3a90c2d75d2866 Non-ASCII PATH entries resolve cleanly during PowerShell discovery

**Wide-character Windows environment lookup and leak-free subprocess setup** · 主规格

- **WHEN** `resolve_powershell()` inspects `PATH` or `ProgramFiles` containing non-ASCII Unicode characters on Windows
- **THEN** wide-character environment lookup resolves the paths without ANSI codepage corruption.

### S-a3823a595ff77b1e.951c4f15ce2efb50 Clean command with empty stderr omits stderr spill reference

**Completed empty command streams omit zero-byte spill references and launch failures expose structured OS diagnostics** · harden-coding-tools-and-group-markdown (ADDED)

- **WHEN** `run_command` executes a command that writes to `stdout` and produces 0 bytes on `stderr` and exits cleanly
- **THEN** the returned JSON contains `ok: true`, `exit_code: 0`, `stderr: ""`, `truncated.stderr: false`, and omits `spill.stderr` (while retaining `spill.stdout` for non-empty `stdout`)

### S-534e74e5b9c44c25.968d25208f672db3 Process spawn failure keeps Chinese `error` and exposes structured `os_error`

**Completed empty command streams omit zero-byte spill references and launch failures expose structured OS diagnostics** · harden-coding-tools-and-group-markdown (ADDED)

- **WHEN** `subprocess::run` fails to spawn a child process (`started == false`)
- **THEN** the failure result returns `ok: false` with a readable Chinese `error` string plus structured `os_error` (non-zero OS error code) and `os_error_message` explaining why process creation failed
