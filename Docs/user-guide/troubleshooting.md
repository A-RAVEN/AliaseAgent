# 常见现象与排查

## 这是什么

一份「看到这个现象，它是什么意思，下一步做什么」的对照表。**表里每一条都是代码里确实会产生的东西**（错误文案可以从代码里原文核到），不是猜测。

## 日志在哪

```
%USERPROFILE%\.aliasagent\logs\sidecar.log
```

Windows 上就是 `C:\Users\你的名字\.aliasagent\logs\sidecar.log`。应用自己打印的提示带 `[AliasAgent]` 前缀；模型请求失败时，日志里能查到 HTTP 状态码和服务端返回的原文。

以上是日常版的位置。开发版查 `~/.aliasagent-dev/`，测试查本次临时数据根。各环境的数据库、配置、心跳、事件包和日志使用相同的相对路径。先确认出现问题的窗口属于哪个环境，再看对应日志。

## 对照表

| 你看到的 | 它是什么 | 下一步 |
|---|---|---|
| 启动后整屏 `Configuration Error`，下面有 `Invalid JSON in <路径>: ...` | 配置文件不是合法 JSON | 按提示的路径打开文件修好语法，重启应用。详见 [配置](configuration.md) |
| 启动后整屏 `Configuration Error`，下面有 `Unexpected data structure in <路径>: ...` | JSON 合法但结构不对：少了 `api_key`、少了 `general`、某个字段类型不对 | 对照 [配置](configuration.md) 里的完整示例补齐 |
| 又弹一次欢迎对话框 | 没有配置文件，或者 `general` 里没有可用的 `max_context_tokens` | 按对话框填，或直接改文件补上这个键 |
| 对话框里红字 `Please enter an API key` / `Please enter a valid max context token count (a positive integer)` | 首启对话框的输入不合法 | 填 key；token 数填正整数 |
| 对话里一条以 `Error: ` 开头的回复 | 这一轮请求失败，冒号后面是原因 | 按原因处理：key 无效、欠费、服务地址写错、网络不通。具体 HTTP 状态在日志里 |
| 回复里是 `Provider "xxx" not found.` | agent 里写的 `provider` 在 `providers` 里找不到同名的项 | 两边名字改成一致。详见 [配置](configuration.md) |
| 回复里是 `No agent type configured.` | 配置里没有名字叫 `general` 的 agent | 加上 `general` |
| 工具卡片状态 `Error`，结果是 `Access denied: path outside workspace` / `path traversal not allowed (..)` / `absolute path not allowed` | 模型想碰当前工作区以外的文件，被拒了 | 这是**故意拦的**；把你的要求改成当前工作路径下的相对路径。工作区**缺省**是用户主目录，单聊 / 群可以改到别的目录（见 [文件工具](tools-file.md)） |
| 在文件夹选择框里点「选择此目录」后框内提示「不存在」/「不可用」 | 该目录不可用（被删了、没有访问权限，或不是目录） | 在框里换一个目录再确认（框不会自动关，已保存的路径也没变）；路径是默认根 + 软围栏，不是沙箱，`run_command` 仍以你的权限执行、不可撤销，详见 [web 核心](web-core-shim.md) |
| 在文件夹选择框的地址栏输入路径后回车，框内提示「读取目录失败：…不存在 / 不是目录 / 绝对路径」 | 地址栏输入的路径不可用（打错、相对路径、指向文件）。核心拒绝后**不会跳转** | 改对再回车，或直接点选目录；框内列表与地址栏仍停在原文件夹，已保存的工作路径不受影响 |
| 工具卡片结果里有 `File too large for edit_file (>1MB)` / `Cannot edit binary or non-text file` | 这个文件超出 `edit_file` 的处理范围 | 让它整份重写（`write_file`），或者你自己改 |
| 工具卡片结果是 `No search providers configured` | 一家搜索服务都没配，模型却在搜 | 在配置里加 `zhipuai` 或 `kimi` 的 `api_key`。详见 [联网工具](tools-web.md) |
| 工具卡片结果是 `Fetch failed: internal address not allowed` | 想抓本机或内网地址，被拒了 | 这是**故意拦的**；换成公网地址 |
| 模型完全不知道有浏览器工具 | 启动探测没通过（缺 Playwright / 没有可用的 Edge 或 Chromium） | 装好后重启应用。详见 [浏览器工具](tools-browser.md) |
| 弹出一个浏览器窗口自己在动 | 模型在用浏览器工具，**设计如此** | 不用管，也别手动关那个窗口（关了下一步会重开） |
| 对话越来越短、前面出现 `## 更早上下文(压缩xN,非用户发言)` 这样的开头 | 长对话被压缩了，老内容换成了摘要 | 正常行为；想少压就调大 `compaction_threshold_percent`。详见 [上下文压缩](context-compaction.md) |
| 日志里一行 `compaction_threshold_percent=... is absent or not an integer in 1..100 — using the default 25% ...` | 这个键的值不合法，按 25% 走了 | 改成 1 到 100 的整数 |
| 日志里 `browser_available probe failed: ...` | 启动时探测浏览器环境时抛了异常 | 按后面的异常信息查；四个浏览器工具这次不会出现 |
| 日志里 `Search infra init failed` / `Failed to parse search config: ...` | `search` 这一块的配置有问题 | 对照 [配置](configuration.md) 检查 `search` 段 |

## Codex 群主没有开始派工

群成员列表中的「群主」徽标表示任命已保存。应用会把内部派工工具 `group_route` 交给现任群主，无需在模板里勾选它。本轮在获取工具目录时失败，其他成员就会等不到任务。请根据群聊顶部的失败原因处理。

| 群聊或桌面提示 | 怎么恢复 |
|---|---|
| 无法连接本地工具服务 | 连接恢复后，在原群重新发送任务。若持续失败，等其他任务收尾，从系统托盘右键「退出」，再打开同一版本的应用，回到原群发送。 |
| 无法读取 Codex 工具目录，或等待读取超时 | 在原群重新发送。如果反复失败，记下时间和成员名，查看该环境的 `logs/desktop-shell.log`。 |
| Codex 工具目录缺少 `group_route` | 查看成员旁的群主徽标，确认目标成员后在原群重试。如果任命正确仍报错，保留群聊和错误记录，便于定位目录同步问题。 |
| 桌面提示本地核心连接异常，但窗口还能显示原对话 | 现有窗口连接有时还能工作，而新连接已经失败。使用托盘「退出」后重新打开同一版本。桌面壳会在该环境的 `logs/incidents/` 下保留一次轻量连接诊断。 |

开发版查看 `%USERPROFILE%\.aliasagent-dev\logs\desktop-shell.log`，日常版查看 `%USERPROFILE%\.aliasagent\logs\desktop-shell.log`。同一日志目录下的 `incidents/<时间戳>/connection.json` 记录首次连接故障和端口观测。恢复后在原群重新发送即可继续派工。

## 核心假死 / 无响应

如果界面一直转圈、发不出消息或页面不再更新，先确认托盘图标是否还在、日志中有没有核心退出码。Windows 发布版的 Rust 宿主是 `aliasagent-core.exe`，业务进程是 `aliasagent-worker.exe`。开发版两者都叫 `aliasagent-core.exe`，业务进程带 `--native-worker` 参数。

收到「核心已退出」提示时，先查看桌面壳日志并按提示从托盘重启核心。直接对壳管理的核心调用 `core.shutdown` 也会触发这个提示。若核心仍在运行，桌面壳按以下方式判断是否假死。

- 桌面壳在核心就绪后一直看两路独立信号：每 `core.health.ping_interval_ms`（默认 5 秒）一次 WS `core.ping`，以及心跳文件 `core.heartbeat` 的新鲜度（每 `core.health.heartbeat_interval_ms` 默认 5 秒写一次，停更阈值是它的 3 倍）。**只有两路同时异常**才判定假死（防误报），最坏约 24 秒发现。
- 判定后**先抓现场、再恢复**：证据落进事件包 → 礼停旧核心（超时则终止进程树）→ 重新启动 → 等就绪 → 窗口重新加载。恢复成功会弹一个托盘气泡：`检测到核心无响应，已抓现场并重启`。
- 关闭自动重启或仍在冷却期时，壳保留现场并提示你手动重启。整机断电、蓝屏等情况需要手动启动应用。

**事件包位置**。下文列出日常版路径。开发版改用 `~/.aliasagent-dev/`，测试版使用本次测试的临时数据根。

```
%USERPROFILE%\.aliasagent\logs\incidents\<时间戳>\
```

`<时间戳>` 形如 `20261129-230206`（`yyyyMMdd-HHmmss`）。目录里逐次包含：

| 文件 | 内容 |
|---|---|
| `incident.json` | 判定类别（`假死`）、两路信号各自的读数、证据阶梯每一级的成败、时间线 |
| `core.dmp` | Rust 业务进程的 Windows MiniDump，可用 WinDbg 或 Visual Studio 查看原生调用栈。采集失败时先查看 `incident.json` 中的原因 |
| `snapshot.txt` | 壳侧快照：进程与线程状态、`netstat -ano` 里与该核心端口/pid 相关的连接、壳与 sidecar 日志尾部、心跳读数 |

**按以下顺序查找证据**

1. `~/.aliasagent/logs/incidents/` 中的最新事件包。先核对 `incident.json` 的判定与信号读数，再看进程转储和 `snapshot.txt`。
2. `~/.aliasagent/logs/desktop-shell.log` 尾部 —— 壳视角：核心退出与退出码、假死判定、礼停/终止、排水丢弃计数。
3. `~/.aliasagent/logs/sidecar.log` 尾部 —— C++ 侧车视角：browser-record、API 错误、崩溃前输出。
4. `~/.aliasagent/crashes/` —— C++ minidump 与 `crash.log`。
5. 进程与端口实况。通过任务管理器和 `netstat -ano` 对照进程号、时间与端口（日常版默认 16705，开发版默认 16706）。仅凭 CPU 空闲或端口仍在监听无法确定是否假死。

**退出超时**。桌面壳在强制结束进程树前，会把证据另存到 `%TEMP%\AliasAgent-shutdown-<随机串>\`。先查看 `incident.json` 中的进程身份、端口、锁和采集结果，再按 PID 查看仍存活的宿主和业务进程的 `host-<PID>.dmp`、`worker-<PID>.dmp`。这个目录独立于测试数据目录，清理临时文件前请先保留它。

**敏感信息**。转储可能含密钥和聊天内容。先检查并脱敏 `incident.json`、`snapshot.txt` 和相关日志，按需分享。请勿公开上传转储文件。

**想关掉自动恢复**：把 `core.health.auto_restart` 设为 false（见 [配置](configuration.md)）。关闭后假死只抓证据 + 弹托盘提示，需要你右键托盘菜单点「重启核心」。

**cooldown 内第二次假死不会自动重启**：`core.health.auto_restart_cooldown_ms`（默认 10 分钟）窗内再次假死时，只抓证据 + 提示（托盘气泡写明「冷却窗内不自动重启」），这是为了不让重启循环掩盖原因 —— 此时按提示点「重启核心」。

**调试钩子仅用于隔离测试**。`core.debug_hooks=true` 时允许通过 `debug.stall` 指定 `seconds`，模拟业务进程无响应。日常使用请保持关闭，详见 [配置](configuration.md)。

## 还想更深入时

- **模型这一步到底看到了什么** → 切到「真实上下文」那一屏看，见 [真实上下文视图](real-context-view.md)。
- **想知道为什么它开始压缩了** → 见 [上下文压缩](context-compaction.md) 里的阈值算法。
- **开发相关的排查**（崩溃、C++ 侧车、ASan 构建）不在本手册范围内，见仓库里的 `DEBUGGING.md`。
