# 常见现象与排查

> **禁止另行采集对话数据。** 通过现有 CLI 直接核对原群相关成员的真实上下文和已有记录。禁止另设监听、轮询抓取、导出正文、复制数据库或另存快照。截图只核对界面，不能只凭前端消息判定对话过程。

## 这是什么

一份「看到这个现象，它是什么意思，下一步做什么」的对照表。**表里每一条都是代码里确实会产生的东西**（错误文案可以从代码里原文核到），不是猜测。

## 日志在哪

```
%USERPROFILE%\.aliasagent\logs\sidecar.log
```

Windows 上就是 `C:\Users\你的名字\.aliasagent\logs\sidecar.log`。应用自己打印的提示带 `[AliasAgent]` 前缀；模型请求失败时，日志里能查到 HTTP 状态码和服务端返回的原文。

以上是日常版的位置。开发版查 `~/.aliasagent-dev/`。各环境的数据库、配置、心跳、事件包和日志使用相同的相对路径。先确认出现问题的窗口属于哪个环境，再看对应日志。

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
| 文件搜索提示 `path traversal not allowed (..)` 或 `absolute path not allowed` | 搜索目录写进了匹配规则 | 用 `root` 设置搜索目录，规则只写文件名样式。普通读写可直接用本机绝对路径，详见[文件工具](tools-file.md)。 |
| 在文件夹选择框里点「选择此目录」后框内提示「不存在」/「不可用」 | 该目录不可用（被删了、没有访问权限，或不是目录） | 在框里换一个目录再确认（框不会自动关，已保存的路径也没变）；路径是默认根 + 软围栏，不是沙箱，`run_command` 仍以你的权限执行、不可撤销，详见 [web 核心](web-core-shim.md) |
| 在文件夹选择框的地址栏输入路径后回车，框内提示「读取目录失败：…不存在 / 不是目录 / 绝对路径」 | 地址栏输入的路径不可用（打错、相对路径、指向文件）。核心拒绝后**不会跳转** | 改对再回车，或直接点选目录；框内列表与地址栏仍停在原文件夹，已保存的工作路径不受影响 |
| 工具卡片结果里有 `Cannot edit binary or non-text file` | 文件开头含 NUL 字节，可能是二进制文件或 UTF-16 文本 | 核对文件类型和编码。文本可以另存为 UTF-8 后再读写，二进制文件请用支持该格式的工具处理 |
| 工具卡片结果是 `No search providers configured: configure search.deepseek, search.zhipuai, or search.kimi in config.json` | 一家搜索服务都没配，模型却在搜 | 在配置里加 `search.deepseek`（模型本身走 DeepSeek 时可写空对象）、`search.zhipuai` 或 `search.kimi` 的 `api_key`。详见 [联网工具](tools-web.md) |
| 工具卡片结果是 `None of the requested providers are configured; available: <后端名>` | 点名要的后端都没配；`available:` 后面只列当前已配置的后端名 | 按 `available:` 里列出的后端重试，或补齐点名的后端配置。`web_fetch` 不需要搜索配置，照样可用 |
| 模板列表里 `toolStates.web_search` 为 `available: false`，原因是「未配置可用搜索后端（支持 deepseek、zhipuai、kimi）」 | 未配置任何可用搜索后端，`web_search` 按设计不对模型暴露 | 要搜索就按 `search.deepseek` / `search.zhipuai` / `search.kimi` 配一家；只想抓网页不需要它，`web_fetch` 独立可用 |
| 工具卡片结果是 `Fetch failed: internal address not allowed` | 想抓本机或内网地址，被拒了 | 这是**故意拦的**；换成公网地址 |
| 模型完全不知道有浏览器工具 | 启动探测没通过（缺 Playwright / 没有可用的 Edge 或 Chromium） | 装好后重启应用。详见 [浏览器工具](tools-browser.md) |
| 弹出一个浏览器窗口自己在动 | 模型在用浏览器工具，**设计如此** | 不用管，也别手动关那个窗口（关了下一步会重开） |
| 对话越来越短、前面出现 `## 更早上下文(压缩xN,非用户发言)` 这样的开头 | 长对话被压缩了，老内容换成了摘要 | 正常行为；想少压就调大 `compaction_threshold_percent`。详见 [上下文压缩](context-compaction.md) |
| 回复中断并提示「检测到连续缓存未命中并超出安全保护阈值，已主动暂停本轮」（`cache_miss_storm_stopped`） | 某次大上下文运行在支持缓存计数的端点上连续缓存未命中且累计未命中输入超过安全保护阈值，核心主动中止以防雪崩扣费 | 历史记录、已完成工作与上下文压缩均已完整保留；请通过 `context.usage.list` 或成员「真实上下文」核对 `prefixChanged`/`prefixChangeReason`/`cacheMetrics` 与上游缓存路由后重试 |
| 成员上下文视图显示「最近压缩失败」或 `group.view` 返回 `compactionLastError` | 最近一次 L1/L2 摘要在校验（如说话人标记非法）或发布阶段失败 | 核对 `compactionLastError.outcome`/`reason`/`firstMarkerKind` 与 `context.usage.list` 原件；系统保留完整原文，不会重复扣费重跑已预留区间 |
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

先看托盘通知。**服务恢复后，请回到原对话核对回复和操作结果。** 如果之前让成员写文件、下单或发送消息，先检查是否已经生效，避免重复执行。

| 看到的提示 | 下一步 |
| --- | --- |
| 服务已恢复 | 可以继续使用。检查之前的回复是否完整。 |
| 核心无响应，自动重启已关闭 | 右键点击托盘图标，选择「重启核心」。 |
| 核心短时间内再次无响应 | 为避免连续重启，这次需要右键点击托盘图标，选择「重启核心」。 |
| 自动重启失败，服务尚未恢复 | 右键点击托盘图标，选择「重启核心」重试。如果仍失败，按下文核对日志。 |

如果通知说核心已退出，请记录退出码并手动重启。进程意外退出不会触发自动重启。正常退出应用时无需处理。整机断电、蓝屏或操作系统直接杀死进程时，应用可能来不及记录或恢复。

桌面端定期检查本地服务能否回答请求和心跳文件 `core.heartbeat` 是否更新。两路都异常才判定无响应。发现故障后先尝试在本机保存现场，再按设置决定是否自动重启。只有确认旧进程已退出才会启动新核心。采集失败时可查桌面壳日志。启动方会实时收到告警，包含诊断信息和优先处理故障的要求。

**事件包位置**。下文列出日常版路径。开发版改用 `~/.aliasagent-dev/`，测试版与开发版指同一实例。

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

**敏感信息**。转储可能含密钥和聊天内容。先检查并脱敏 `incident.json`、`snapshot.txt` 和相关日志，按需分享。转储文件仅留本机，不外发。

**想关掉自动恢复**：把 `core.health.auto_restart` 设为 false（见 [配置](configuration.md)）。关闭后假死只抓证据 + 弹托盘提示，需要你右键托盘菜单点「重启核心」。

两次自动重启之间的最短间隔由 `core.health.auto_restart_cooldown_ms` 控制，默认 10 分钟。上一次尝试失败也计入间隔。

**调试钩子仅用于隔离测试**。`core.debug_hooks=true` 时允许通过 `debug.stall` 指定 `seconds`，模拟业务进程无响应。日常使用请保持关闭，详见 [配置](configuration.md)。

## 还想更深入时

- **模型这一步到底看到了什么** → 切到「真实上下文」那一屏看，见 [真实上下文视图](real-context-view.md)。
- **想知道为什么它开始压缩了** → 见 [上下文压缩](context-compaction.md) 里的阈值算法。
- **开发相关的排查**（崩溃、C++ 侧车、ASan 构建）不在本手册范围内，见仓库里的 `DEBUGGING.md`。
