# AliasAgent

AliasAgent 的 Windows 桌面版使用 WebView2 和 C# 桌面壳，Rust 提供宿主、业务进程和管理 CLI，C++ sidecar 提供网关与工具。Android 客户端连接 PC 上的同一核心。日常版需保留完整版本目录，双击 `AliasAgent.Desktop.exe`。详见[桌面壳指南](Docs/user-guide/desktop-shell.md)。

## 源码开发环境

Windows x64，PowerShell 7.3+，Rust MSVC 工具链，.NET 10 SDK，Visual Studio 2026 C++ 桌面开发工具和 CMake，Node.js 22 与 npm。安装 WebView2 Runtime。设置 `VCPKG_ROOT` 并准备 `curl[schannel]:x64-windows`、`zlib:x64-windows` 和 [tools/rg.exe](Docs/ripgrepDoc.md)。

## 构建 & 运行

```powershell
.\run.bat -BuildOnly
# 开发时从以下两个入口选一个
.\run.bat
.\run.bat -Headless
# 另一个终端访问已启动的开发版
.\scripts\aliasagent.cmd --profile dev call core.ping --empty
```

`run.bat` 优先使用 PATH 中的 Cargo。本机已备有 `build/rust-toolchain/{cargo,rustup}` 时，缺少系统 Cargo 可使用该工具链，仅影响本次启动。单独运行 Cargo 和发布脚本时仍需设置工具链环境。

开发 DLL 由 `scripts/rebuild_sidecar.ps1` 单独构建，`build/dev-native/current.txt` 指向本次内容对应的版本目录。开发壳位于 `shell/dist`。发布版从自身的 `native` 目录加载 DLL，使用同目录下的 `aliasagent.exe`。`scripts/build_windows_release.ps1 -Version <版本号>` 仅构建独立目录，不安装；可使用 `scripts/package_windows_release_zip.ps1 -ProgramRoot <版本目录> -OutputDirectory <输出目录> -VerifyRoundTrip` 打包标准化 ZIP 与双哈希清单（或经 `.github/workflows/windows-release.yml` 手动触发生成 GitHub Release 草稿，本机可用 `scripts/test_windows_release_packaging.ps1` 验证），详见[桌面壳指南](Docs/user-guide/desktop-shell.md#构建完整版本目录)。旧版回退使用预留的完整版本目录及一致的数据备份。

## 配置

首次启动应用会弹出一个两步向导，先填 Provider 的名字、网关地址与 API key，再填上下文窗口。日常版沿用 `~/.aliasagent/config.json`，开发版写入 `~/.aliasagent-dev/config.json`。之后可以在会话侧栏的 `Providers` 入口管理 Provider 和探测网关的模型目录。

## 功能文档索引

每个功能一份使用说明（面向使用者，不假设你读过代码）：

| 功能 | 一句话说明 |
|------|-----------|
| [配置](Docs/user-guide/configuration.md) | 配置文件在哪、每个键什么意思、缺 key 或写错 JSON 会看到什么；`input_modalities` 决定模型能不能收图 |
| [Agent 模板](Docs/user-guide/agent-templates.md) | 侧栏 `Agents` 菜单：列出、添加、修改模板；`template.list` 提供只读开发角色预设 `rolePresets`（`dev-owner`、`dev-coder`、`dev-reviewer`）；模板名创建后不可改，修改只对之后创建或恢复的实例生效 |
| [管理 CLI](Docs/user-guide/agent-management-cli.md) | Windows 正式版自带 aliasagent.exe；可离线查方法、创建模板、指定群主，并按发送 ID 等待和核对成员交付 |
| [外部编程 Agent 协作流](Docs/user-guide/external-dev-workflow.md) | 外部 Agent 通过纯 CLI `aliasagent dev-group`（`open`/`list`/`delegate-wait`/`wait`/`status`/`summary`）与 `participant` 以真实外部身份建群派工、续等与查状态并获取交付摘要 |
| [独立调用者的作者身份与授权边界](Docs/user-guide/independent-agent-access.md) | 应用外调用者在模型与历史里的两类作者标注（已获本群委托权限的正式委托 vs 普通外部发言）、撤销与改名、与用户身份的边界 |
| [角色卡与提示词库](Docs/user-guide/scenario-prompts.md) | 按场景选卡、预览每位成员的指令、通过 CLI 组装模板 |
| [Provider 与模型目录](Docs/user-guide/provider-models.md) | 侧栏 `Providers`：增删改 Provider、点"探测"拉取网关模型目录（窗口/模态/档位回填模板）、四类计数与失败原因、已知限制 |
| [外部执行器 Codex 和 Antigravity](Docs/user-guide/external-harness-agent.md) | 可选 CLI、模型和工具配置、权限边界与排障 |
| [子 Agent](Docs/user-guide/agent-subagents.md) | `spawn_subagent`：一次性子 Agent 怎么用、同步等待、独立历史、工作区继承、只回传结论、取消与限制 |
| [对话](Docs/user-guide/chat.md) | 新建/删除会话、发消息、**贴图片给模型看**、工具卡片与思考卡片、会话标题 |
| [真实上下文视图](Docs/user-guide/real-context-view.md) | 看模型这一步**实际**收到了什么（系统提示词、工具、每条消息） |
| [上下文压缩](Docs/user-guide/context-compaction.md) | 压缩时机、阈值设置、群聊摘要和旧会话恢复 |
| [文件工具](Docs/user-guide/tools-file.md) | 读写/编辑/查找文件这七个工具（含 `read_image` 让模型看图）、工作区边界、各类拒绝 |
| [联网工具](Docs/user-guide/tools-web.md) | 搜索、抓网页、当前时间；搜索可以走 DeepSeek 自己的（不用另买 key），也可以配付费服务 |
| [浏览器工具](Docs/user-guide/tools-browser.md) | 开真实浏览器窗口操作网页；下载与权限请求会被拦 |
| [命令行工具](Docs/user-guide/tools-command.md) | 本机 PowerShell、命令转后台和完成通知。没有沙箱，操作不可撤销 |
| [技能](Docs/user-guide/skills.md) | 把反复要用的做法写成 `SKILL.md` 放进 `~/.aliasagent/skills/`，助手按需自动加载；格式兼容开放规范 Agent Skills，装法=放文件（下一条消息就生效，无需重启），无开关 |
| [斜杠命令](Docs/user-guide/slash-commands.md) | 输入 `/技能名 正文` 显式让这一条按某技能处理：模型收到"先加载技能"的指示，对话气泡、标题与落库仍是原文；未命中静默透传 |
| [无头核心与 web 客户端（完整聊天屏）](Docs/user-guide/web-core-shim.md) | 无头 Rust 核心 + WebSocket JSON-RPC + 本机静态服务 + 完整聊天屏（卡片折叠/贴底跟随/跳底按钮/虚拟滚动/分页/自动重连与心跳）；固定端口（`--port` > `core.port` > 默认 16705）、`core.shutdown` 优雅停机、单实例守卫、回退方式、开发期 Vite 代理、参数键表与已知限制 |
| [Windows 桌面壳](Docs/user-guide/desktop-shell.md) | 双击 `AliasAgent.Desktop.exe` 得到窗口：托盘常驻、关窗只隐藏、托盘「退出」才停核心；固定端口怎么改、`--selftest` 无窗口自检、启动失败会看到什么、两把锁的区别、已知限制与回滚 |
| [web 管理屏](Docs/user-guide/web-management.md) | 在浏览器里管会话（新建/改名/删除/切模板）、贴图片、看占用环与真实上下文、管 Provider 与 Agent 模板、空配置首启向导；密钥不回显、模板与 Provider 删除带引用守卫、图片上限取既有常量 |
| [手机 Web 聊天](Docs/user-guide/mobile-web.md) | 在手机上访问 PC 的会话、群资料和文件预览，使用 USB 做本地验收 |
| [群聊（组会话与成员）](Docs/user-guide/group-chat.md) | web 组视图：建组/加成员/编辑覆盖层/**群工作路径（右栏顶部显示与切换，落库、重启后保留、切换传播到成员）**/**自发反应（默认开）/ 并行反应（新建组默认开、旧组升级后关；成员空闲即起跑，慢成员不挡别人）/ 异步发送永不拒绝用户（链中再发被吸收或排队）/ 每组轮数上限（默认 8，每条用户触发一份预算；并行下只停新启动、不打断在途）/ 点名**；成员共享一份原文、各自只看得到自己的私有过程；并行链按完成顺序落 steps、部分失败在链结束提示中点名失败成员、可取消（取消全部在途成员）、达上限优雅停；共享工作区写排队（`write_file`/`edit_file`）、逐成员真实上下文与占用环、已知限制 |
| [常见现象与排查](Docs/user-guide/troubleshooting.md) | 看到某个报错是什么意思、下一步做什么、日志在哪 |
| [MCP 服务器（外部工具）](Docs/user-guide/mcp.md) | 在 `config.json` 的 `mcp` 块接外部 MCP 服务端（stdio 子进程 / Streamable HTTP）：工具名形状 `mcp__<服务器>__<工具>`、两代协议自动协商、`mcp.status` 看状态、失败长什么样、没有沙箱/审批的已知限制 |

**两条最容易踩的前提：**

- **文件类工具只能碰工作区里的路径**，而工作区**缺省是你的用户主目录**（单聊 / 群可以在界面里改到别的已存在目录）—— 越界的路径会被直接拒绝（不会悄悄放行）。工作区不是沙箱：`run_command` 仍以你的权限执行、不可撤销。
- **`web_search` 需要付费搜索服务的 key**（`zhipuai` 或 `kimi`）；没配的话模型根本没有搜索工具。

## 测试

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。

见[测试指南](Docs/TESTING.md)。CLI 与协议测试和双端界面证据分别记录。

## 项目结构

| 路径 | 内容 |
|---|---|
| `rust/core-host/` | Rust 宿主、业务、CLI 和兼容性测试 |
| `sidecar/` | 原生网关、工具与 Catch2 测试 |
| `shell/` | Windows 壳、进程监督与故障取证 |
| `web/` | 桌面与移动界面、组件和协议测试 |
| `scripts/` | 开发、发布、管理与证据采集 |
| `openspec/` | 规格、变更和验收记录 |
