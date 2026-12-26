# Codex 独立存储验证

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> **2026-12-17 复审更正。** 撤回完整交付结论。本机 Codex 接预编响应只验证协议集成。真实账号登录、模型交付、桌面列表、旧单聊迁移与冲突保护待补（C1–C4、F1、F6）。见[统一修复与验收](../2026-12-19-resolve-archive-review-findings/acceptance.md)。以下为原始记录。

## 2026-12-17 协议对照

使用本机 codex-cli 0.177.4，临时 USERPROFILE、独立旧目录 desktop、目标 separate、旧成员索引 member、新索引 member/new。清空继承的模型凭据，代理仅指向本机关闭的端口，没有连真实模型。通过 App Server 的 thread/inject_items 写入两条合成输入。原始输出位于 build/ux-recovery-1217/phase-*.log，证据目录 codex-probe。合成线程 ID 为 01a2802b-dc89-7d22-99f6-b6ddfd7242bd。

| 操作 | PID | 结果 |
| --- | --- | --- |
| 创建旧会话 | 40720 | originator 为 aliasagent。旧索引记录 sessions 下的 76,783 字节文件 |
| 按副本路径恢复 | 45036 | 同一 ID，路径有扩展前缀。原脚本字符串判等失败，两文件均仍为 76,783 字节 |
| 仅调整路径核对，继续写入 | 26708 | 文件身份符合预期，仅副本增长至 77,459 字节 |
| 重启，仅按 ID 恢复 | 23284 | 仍指向副本 |
| 核对并归档合成原件 | 14608 | 旧索引 archived=1，原件保留在 archived_sessions。新索引 archived=0，副本仍在 sessions |

各进程退出码 0。首个断言失败仅发生在协议脚本，未改变测试数据。此项证明本机协议与落盘路径，产品端另列。

## 通过 AliasAgent CLI 的真实 Codex 联调

运行 web/e2e/stage2_installed_codex.mjs --storage，程序是独立的本地 Debug 核心、业务进程和仓库 CLI，不是发行包。合成用户目录与项目外真实用户隔离，代理仅本机，Codex 为系统已安装的 exe，Responses 为本地合成回答。操作包括 config.save、template.save、group.create、agent.send、message.query、core.shutdown。宿主按端口和 launchId 核对工作进程。桌面文件监测使用测试目录，不检查用户真实侧栏。

- 首轮接通后，账号读取被既有宿主命令白名单拒绝。[失败回执](evidence/failed.json) · [清理](evidence/failed-host.json)。在普通会话允许 refreshToken=false 的 account/read。额外创建的归档进程只接受已核对 ID 的 thread/read 与 thread/archive。旧脚本沿用旧单聊创建方式，新增 storage 分支用当前群主的 group_route 提交，按 group_members 读取绑定。
- [新建和重启](evidence/fresh.json)。群 9d7ee218-3186-4c9d-973c-d19722322d6d。两轮实际发言各一次，重启后读到第一轮，继续原 ID。两次上游请求期间和退出后确认模拟桌面目录只有原哨兵文件，独立目录仅一份对应会话。[首次退出](evidence/fresh-host-1.json) · [重启后退出](evidence/fresh-host-2.json)
- [从旧核心升级](evidence/upgrade.json)。群 5f2bf7f4-a0dc-47d6-8ac9-32fd36c299f4。旧核心先在测试桌面写入，升级后同 ID 在独立目录继续并交付。受限归档进程 PID 7344 成功把旧记录放入 archived_sessions。没有修改个人哨兵文件。[旧核心退出](evidence/upgrade-host-1.json) · [新核心退出](evidence/upgrade-host-2.json)
- 核心与 Codex 均已退出，50784、64853、62945、64055、63395 无监听。临时测试目录的可选浏览器 sidecar 缺少依赖，探测返回 win32=126。使用的群聊桥由 Rust 提供，本轮没有验证浏览器工具。各组完整现场保留在 build/ux-recovery-1217/codex-*。
- codex-tests 和 codex-login 共 8 项定向 Rust 测试通过。覆盖成员和单聊的索引、目录重定向、缓存及未登录指引、旧记录创建方和 ID、未写入或源文件变化拒绝归档、角色授权、受管进程取消和重启。CLI 联调后将账号提示提取为函数、为缓存读取增加同样的目录检查，由定向测试覆盖。

纯存储变更，无新界面操作。未启动用户日常版，未使用真实登录，未采集用户 Codex 侧栏或本项双端 GUI。测试仅证明隔离目录、CLI 交付和协议行为，不能把后台记录当作真实界面证据。
