# AliasAgent

Flutter 桌面 AI 对话应用，通过 dart:ffi 调用 C++ Sidecar 动态库。Windows 日常版可直接从完整版本目录双击运行。源码开发版使用独立的会话、配置和端口。构建、搬移和恢复步骤见[Windows 桌面壳指南](Docs/user-guide/desktop-shell.md)。

## 源码开发环境

- Flutter 3.x+
- Visual Studio 2022（Windows 桌面开发）
- [vcpkg](https://github.com/microsoft/vcpkg)（C++ 依赖管理）
  - 安装后设置环境变量 `VCPKG_ROOT`
  - 已安装包：`curl`、`nlohmann-json`

## 构建 & 运行

Windows 日常版请复制整个版本目录，双击其中的 `AliasAgent.Desktop.exe`。以下命令用于源码开发。

### 快速开始

```powershell
# 在 Windows 仓库根目录编译并启动开发版
./run.bat
```

### Rebuild 脚本

脚本执行：检测 vcpkg → clean → configure → build → 部署 DLL。

| 终端 | 命令 |
|------|------|
| Bash | `bash scripts/rebuild_sidecar.sh` |
| PowerShell | `.\scripts\rebuild_sidecar.ps1` |
| CMD | `scripts\rebuild_sidecar.bat` |

**参数：**

| 脚本 | Debug 构建 | Release 构建 | 构建后 run |
|------|-----------|-------------|-----------|
| `.sh` | `bash scripts/rebuild_sidecar.sh` | `bash scripts/rebuild_sidecar.sh Release` | `bash scripts/rebuild_sidecar.sh Debug true` |
| `.ps1` | `.\scripts\rebuild_sidecar.ps1` | `.\scripts\rebuild_sidecar.ps1 -BuildType Release` | `.\scripts\rebuild_sidecar.ps1 -Run` |
| `.bat` | `scripts\rebuild_sidecar.bat` | `scripts\rebuild_sidecar.bat Release` | `scripts\rebuild_sidecar.bat Debug run` |

仓库根的 `run.bat` 构建 Windows 应用、发布开发 DLL、运行 FFI 冒烟测试、构建 Web 客户端，然后以 dev 环境启动。手动运行 Flutter 开发版时，在该终端设置 `ALIASAGENT_PROFILE=dev`。开发和测试入口根据 `build/dev-native/current.txt` 加载对应版本的 DLL 和依赖。发布版从自身的 `native` 目录加载。完整测试流程见[测试指南](Docs/TESTING.md)。

## 配置

首次启动应用会弹出一个两步向导，先填 Provider 的名字、网关地址与 API key，再填上下文窗口。日常版沿用 `~/.aliasagent/config.json`，开发版写入 `~/.aliasagent-dev/config.json`。之后可以在会话侧栏的 `Providers` 入口管理 Provider 和探测网关的模型目录。

## 功能文档索引

每个功能一份使用说明（面向使用者，不假设你读过代码）：

| 功能 | 一句话说明 |
|------|-----------|
| [配置](Docs/user-guide/configuration.md) | 配置文件在哪、每个键什么意思、缺 key 或写错 JSON 会看到什么；`input_modalities` 决定模型能不能收图 |
| [Agent 模板](Docs/user-guide/agent-templates.md) | 侧栏 `Agents` 菜单：列出、添加、修改模板；模板名创建后不可改，修改只对之后创建或恢复的实例生效 |
| [管理 CLI](Docs/user-guide/agent-management-cli.md) | Windows 正式版自带 aliasagent.exe；可离线查方法、创建模板、指定群主，并按发送 ID 等待和核对成员交付 |
| [角色卡与提示词库](Docs/user-guide/scenario-prompts.md) | 按场景选卡、预览每位成员的指令、通过 CLI 组装模板 |
| [Provider 与模型目录](Docs/user-guide/provider-models.md) | 侧栏 `Providers`：增删改 Provider、点"探测"拉取网关模型目录（窗口/模态/档位回填模板）、四类计数与失败原因、已知限制 |
| [外部 harness agent（Codex）](Docs/user-guide/external-harness-agent.md) | 把 Codex 当成一种特殊 provider：单聊/群聊可用，Codex 自带工具与上下文；模型/档位发现、进程与失败症状、沙箱与群主限制 |
| [子 Agent](Docs/user-guide/agent-subagents.md) | `spawn_subagent`：一次性子 Agent 怎么用、同步等待、独立历史、工作区继承、只回传结论、取消与限制 |
| [对话](Docs/user-guide/chat.md) | 新建/删除会话、发消息、**贴图片给模型看**、工具卡片与思考卡片、会话标题 |
| [真实上下文视图](Docs/user-guide/real-context-view.md) | 看模型这一步**实际**收到了什么（系统提示词、工具、每条消息） |
| [上下文压缩](Docs/user-guide/context-compaction.md) | 压缩时机、阈值设置、群聊摘要和旧会话恢复 |
| [文件工具](Docs/user-guide/tools-file.md) | 读写/编辑/查找文件这七个工具（含 `read_image` 让模型看图）、工作区边界、各类拒绝 |
| [联网工具](Docs/user-guide/tools-web.md) | 搜索、抓网页、当前时间；搜索可以走 DeepSeek 自己的（不用另买 key），也可以配付费服务 |
| [浏览器工具](Docs/user-guide/tools-browser.md) | 开真实浏览器窗口操作网页；下载与权限请求会被拦 |
| [命令行工具](Docs/user-guide/tools-command.md) | 在你自己的电脑上真的执行 PowerShell 命令；没有沙箱、不能事后撤销 |
| [技能](Docs/user-guide/skills.md) | 把反复要用的做法写成 `SKILL.md` 放进 `~/.aliasagent/skills/`，助手按需自动加载；格式兼容开放规范 Agent Skills，装法=放文件（下一条消息就生效，无需重启），无开关 |
| [斜杠命令](Docs/user-guide/slash-commands.md) | 输入 `/技能名 正文` 显式让这一条按某技能处理：模型收到"先加载技能"的指示，对话气泡、标题与落库仍是原文；未命中静默透传 |
| [无头核心与 web 客户端（完整聊天屏）](Docs/user-guide/web-core-shim.md) | 无头 Dart 核心 + WebSocket JSON-RPC + 本机静态服务 + 完整聊天屏（卡片折叠/贴底跟随/跳底按钮/虚拟滚动/分页/自动重连与心跳）；固定端口（`--port` > `core.port` > 默认 16705）、`core.shutdown` 优雅停机、单实例守卫、回退方式、开发期 Vite 代理、参数键表与已知限制 |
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

完整的测试流程、各层写法、实现规范和调试数据读取方式，见 **[Docs/TESTING.md](Docs/TESTING.md)**（测试分层、单元/widget/集成/live/侧车 C++/冒烟测试、报错处理、log/dmp/截屏输出、如何读 sidecar.log 与 crash 数据）。

| 层 | 命令 |
|----|------|
| Dart 单元 + widget | `flutter test test/unit/ test/widget/` |
| 集成（headless） | `flutter test test/integration/` |
| 窗口 live（真模型） | `flutter test --tags live --run-skipped integration_test/live_file_tools_test.dart -d windows` |
| C++ sidecar | `cmake -B sidecar/build/windows -S sidecar && cmake --build sidecar/build/windows --target sidecar_tests && ctest --test-dir sidecar/build/windows -C Debug` |
| 冒烟 + 视觉回归 | `bash test/smoke/run_all.sh` |
| 静态分析 | `flutter analyze` |

## 项目结构

```
├── lib/                    # Flutter 应用代码
│   ├── main.dart           # 入口 + ChatPage
│   ├── models/             # 数据模型
│   ├── services/           # Config、Repository、SidecarBridge
│   └── ui/                 # 界面组件
├── sidecar/                # C++ 动态库
│   ├── include/            # 头文件 (sidecar_api.h)
│   └── src/                # 实现 (model_gateway, tools)
├── test/                   # Flutter 单元/widget/集成/冒烟 + checkpoint 验证
├── integration_test/       # 窗口 live（真模型）测试套件
├── windows/                # Flutter Windows runner + DLL
├── scripts/                # 构建脚本
├── Docs/                   # 文档（TESTING.md 测试指南等）
├── DEBUGGING.md            # C++ sidecar 调试指南
└── openspec/               # 变更规格说明
```
