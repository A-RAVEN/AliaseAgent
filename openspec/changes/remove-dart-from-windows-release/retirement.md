# 阶段五 · 源码与工具链退役

2026-12-12，香港时间。基线为 `504792b`。本轮只切换源代码和默认构建，未安装、上传、替换用户版本或卸载系统 SDK。

## 迁移范围

从版本树删除 552 个 Dart 文件，分别为 lib 157、bin 2、scripts 1、test 344、integration_test 48。删除 Flutter 平台工程、包清单、旧编译和诊断入口。历史提交和独立旧版本可用于回退。现有 SDK 缓存与本机用户目录留在原处。

| 原有行为 | 当前验证位置 | 本轮证据 |
|---|---|---|
| 方法注册、管理命令、参数、退出码、模板与工具分组 | `rust/core-host/tests/fixtures/public_methods_v1.txt`、`src/bin/aliasagent/tests.rs`、`test/integration/management_cli_smoke.ps1` | 冻结 58 项方法及顺序，不依赖业务源码生成期望值。单个 test 核心验证错误 profile、未绑定端口、中文多行提示词、重复模板、文件读取模板与停止后拒绝。宿主 82740、worker 58740、端口 60281 |
| 任务续查及部分交付 | `rust/core-host/tests/task_cli.rs` | 使用独立协议对端检查 Rust CLI 只轮询状态、保留发送键与部分结果 |
| 单群聊、工具、重启与压缩 | `rust/core-host/src`、`tests/fixtures/compaction_plan.json`、`web/e2e/core_compatibility.mjs` | RC6 的 chat 与 compaction 均通过，[协议回执](evidence/retirement/wire.json)记录 4 次顺序启动、退出和端口释放 |
| 网关回调、取消、摘要与日志归因 | Rust gateway、native/health 和桌面壳 FiMatrixTests | 独立 DLL 测试和下表的停滞、假死、输出过载 |
| 旧桌面窗口、Widget 和 VM service | Web 组件、Windows 壳、原生转储、CLI 与双端实图 | Flutter runner、控件树与 VM 栈专属测试终止。旧版真模型、第三方搜索、浏览器和 UI 测试没有逐例移植或重跑，不能将文件删除数视为用例通过数 |
| 移动接入和历史回退 | `web/e2e/paired_mobile_*.mjs`、Android TLS 夹具与前版完整包 | 新的 Node 夹具 2 项、证书验证通过。本轮未在 RC6 重新配对手机或重做 Android GUI 验收 |

## 构建与检查

- 测试进程 PATH 排除 Dart、Flutter 和 Pub，移除 SDK 指向变量并确认两个命令均不可解析。保留 Rust、C++、.NET、Node 及已有依赖缓存。开发构建使用 `run.bat -BuildOnly -Offline -Catch2Source sidecar/build/windows/_deps/catch2-src`。系统 CMake 4.2.3 的已有缓存里 `CMAKE_CXX_COMPILE_FEATURES` 为空，Catch2 配置失败。与发布入口统一优先使用 VS 自带 CMake 后通过。开发 DLL 目录 `941efa22…` 已验证四项网关导出，隔离注入损坏 DLL 得到 Win32 193，原指针未改变。
- 开发壳 `--selftest` 进程 79516，搜索路径仅 System32。启动、ping、HTTP 首页、关停回执与同锁重启通过，两个核心依次退出 0。常规 Rust 测试 128 项通过，另用开发 DLL 运行默认忽略的 2 项并通过。脚本 `scripts/check_native_sources.py` 检查旧 SDK 调用与 58 个方法的文档行。Windows 清单检查另在 RC5 的隔离副本验证 11 个损坏或缺件场景。
- `scripts/build_windows_release.ps1 -Version 1.6.0-rc.6 -Offline -CargoTargetDirectory build/stage2-rust -Catch2Source sidecar/build/windows/_deps/catch2-src` 由当前源码构建 Web、桌面、sidecar 和 Rust，未复用旧包。默认产物 `build/windows-release/AliasAgent-1.6.0-rc.6-win-x64`，清单 534 个文件。Web 打包有分块体积告警。
- 22:04 在隔离 QA 根，单一真实 WebView2 窗口由 RC6 启动，PATH 仅 System32。核对 RC5 的原始清单与发送 ID，分别执行 `group.task.get`、`send.status` 和 `workspace.show`，未重发。桌面 80088 → 宿主 42468 → 业务 3744，端口 57613。[记录与双版本哈希](evidence/retirement/readback.json) · [进程与加载模块](evidence/retirement/runtime.json) · [群聊原图](evidence/retirement/desktop-group.png) · [单聊原图](evidence/retirement/desktop-single.png)。桌面正常退出，进程与监听已清理。

## 开发制品故障注入

| 场景 | 结果 |
|---|---|
| B1 假死 | test 根端口 58873。在 3160 ms 内由双信号判定，保存 incident.json、snapshot.txt 和 553776 字节的线程信息转储。退出后读取 MDMP 文件头与 MiscInfo PID 65696，与心跳和 Job 所属 worker 相符。宿主 78136 → 85472，仅恢复一次，新 worker 94244 就绪。转储仅在本机保存 |
| B2 日志慢消费 | 宿主 42272，端口 49345。对有界队列注入 5000 行，记录丢弃 4743 行，心跳持续推进，误判 0 次 |
| D 网关停滞 | 宿主 91876，业务 91732，端口 63804。环回网关接受连接后无数据，5003 ms 记录模型、用途、已收 0 字节和等待时长，同期 ping 正常。测试结束均确认实例和端口已释放 |

## 交付边界

[此前 RC5 Android 图文、群聊及浏览器验收](verification.md)按原制品记录。RC6 同根桌面读回不代替 Android 新截图。开发机隐藏 SDK 不能代替独立净机。生产 cpolar 已配对设备跨正式版本续期仍保留，旧 Dart 大编辑故障仅作历史对照。真正发布前须单独记录安装、净机和生产环境结果。
