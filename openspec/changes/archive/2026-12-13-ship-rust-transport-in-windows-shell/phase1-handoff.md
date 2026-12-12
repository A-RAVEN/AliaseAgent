# 阶段 1D 交接

2026-12-12 14:05（香港时间）核对，阶段切换点为 14:10。阶段 1A–1C 已归档。阶段 1D 的源码、RC4 和部分验证已经交付，**本 change 尚未归档，RC4 未公开发布**。未完成的阶段 1 验收保留原任务及证据范围。

## RC4 制品

`build/1d-release-candidates/AliasAgent-1.2.0-rc.4-win-x64` 于 13:57 构建完成。打包脚本验证 426 个文件后才公布候选目录。清单使用 Rust 宿主及生产 旧核心 kernel。路径清单中未见测试 worker、测试 CA、数据库、设备记录或 dump。应用 .NET runtimeconfig 属于正常运行依赖。详细构建日志为 `build/1d-transport-discovery/rc4-build.log`。

| 文件 | SHA-256 |
| --- | --- |
| release-manifest.json | `56af5f245d6834042bfe52d46e9dd19f03ed2128e5ec33245f8b82f8e4734a53` |
| AliasAgent.Desktop.exe | `90723468103a93197a3fb5366ec8aeab399149d4ecbb3ced21ef12f67f740c0a` |
| aliasagent.exe | `14cdda99ef1190b45ec56556fc9c6c750b1cf0243994da663815682fcc554e1e` |
| core/aliasagent-core.exe | `3f93d2611cc332939180a85274191e3ec0d10d694a43c0eea24032a859b201fe` |
| core/alias_agent_core.dill | `9ffa7e9f7864b7b1c048cc8e3975ae8c7bb6c772e92a67639cc489aba93d9233` |

## 已证结果

- **清单与运行身份。** 新增发布验证器静态样本 12/12（两正控、十拒绝）。壳的 `ReleaseLaunchLayoutTests|RuntimeProfileTests` 定向合计 21/21。Rust 参数/上下文与 Job 交接字节定向 4/4。旧核心 健康单测初轮七过一项因日志文案断言失败，恢复原诊断关键词后该项单独通过。进一步区分源码 test、发布壳和进程外实测的口径见[打包证据](verification-packaging.md)。
- **RC2、RC4 自检。** RC2 的 `proof-rc2b/selftest-diagnosis.txt` 记录 Ready、ping、静态页及 shutdown 已应答，进程在 15 秒预算内没有退出。该失败保留。RC4 在同一报告目录的 `candidate-selftest.json` 明确记录退出码 0，包含正常自检的两次顺序启动与关停。两份证据属于不同制品。
- **VM service 关闭。** [独立协议结果](evidence/packaged-vm-service-disabled.json)确认同包 CLI 验证 test 身份，worker 无 TCP 监听，Rust 为唯一环回监听者，占位 URI 删除且无重写，停机后进程、监听、健康文件及锁均释放。此轮为 RC2，但 RC2 生产 kernel SHA-256 与 RC4 相同，Rust 宿主哈希不同。诊断服务开启的实测按具体候选壳记录汇总。
- **1.1.0 真实前版。** `proof-rc2b/previous.json` 和 `previous-released.json` 证明前版生产壳使用合成 daily 根、读写配置、建立合成会话、写入并读回一个 PNG，后释放进程、端口及锁。SQLite schema 为 21，候选前一致性备份仍保留。1.1.0 清单 SHA-256 为 `acc9d4f5137bdde8214e2c250312d530e1b38896b6789949f6e25bafd0a791b7`。
- **RC4 正常壳。** `proof-rc2b/candidate.json` 于 14:02:13 显示 Rust PID 63592、同包 旧核心 PID 77960，端口 55264，工作区静态页正常。本轮实际读取旧附件，并经环回合成网关执行 `read_file`、读回工具结果、改名及 `workspace.show`。合成会话 ID 为 `13f75693-0a8f-4c12-808d-615511329d47`，发送 ID 为 `9c6f46a3-3baa-4b18-9864-7c7088a20b9b`。`candidate.png` 为同一原生 Windows 工作区的命令行只读截图，SHA-256 为 `42c92912c95bb65523199f3a39edaa174fdb463a739bf5897e9c3750667d4af2`。启用态的认证 `getVM` 返回与实际 过渡版业务进程 相同的 PID，未认证请求不能读取 VM 结果。停机与回退另核其完成文件。
- **RC4 正常关停。** 14:02:33 写入的 `candidate-released.json` 确认该 Shell、宿主及 worker 均退出，固定监听和数据锁释放，认证 VM URI 与端口也已清理。SQLite schema 仍为 21。RC4 开启态与 RC2 同生产 kernel 的关闭态均有独立协议证据。
- **回退读写。** `proof-rc2b/rollback.json` 于 14:03:23 记录 1.1.0 真实发布壳在同一隔离根读回 RC4 新会话、实际工具结果与旧附件，并以原管理 CLI 改名为 `1D edbc42e5 rollback write`，随后按同一会话 ID 读回。`rollback-released.json` 确认旧壳及业务进程退出，端口和锁释放，SQLite schema 仍为 21。正式生产移动设备续期单独待验。

## 关停超时取证

超时诊断接入正常桌面关停和发布壳自检。保留证据后才继续清理所属 Job 树。13:49 的受控桌面关停路径收到 shutdown 应答，超过等待预算后确认端口已停止监听，但当时宿主和 worker 仍被观察为存活。以下为本机合成测试 dump，**不属于 RC2 实际自检失败现场**。这次只复读 MiniDump 文件头、目录、ThreadList 和 MiscInfo，不从 dump 猜测卡住的代码。

| 文件（`%TEMP%/AliasAgent-shutdown-b1j1ht4w.ivy/`） | 大小 | PID / ThreadList | SHA-256 |
| --- | --- | --- | --- |
| host-52844.dmp | 981998 | 52844 / 32 | `cf966d6e1ee27b41cc935fe1b3fd07f1fad52492431358034fff216d7dcf8e3b` |
| worker-89364.dmp | 43543 | 89364 / 6 | `1dcad1448fa35b511c74be9b1269f4db7269a0f50596d764a97fa3437083db30` |

两份有 `MDMP` 签名、13 个流，PID 与 `incident.json` 相符。13:53 的另两组受控结果分别记录宿主先退出后保留 worker dump，以及宿主 dump 写入失败（Win32 错误 5）后仍保留 worker dump。记录目录为 `%TEMP%/AliasAgent-shutdown-tzy1aipe.xyy`、`%TEMP%/AliasAgent-shutdown-vikvaptb.qrr`。二进制仅留本机。RC4 成功自检证明正常路径完成，无本轮实际 RC4 自检超时可用于证明其取证分支。

## 尚待核对

- 已有 1A、1C 的占用端口后原实例仍能应答证据，以及 RC2 持锁与释放证据。最终正式候选的外部端点拒绝和同根第二实例拒绝必须有对应运行记录。
- 无 SDK 的干净 Windows x64 主机尚需独立记录。本机移除 PATH 中开发工具与采用只读制品目录的证据独立计算。
- **1D 长时首轮失败。** 驱动报 `等待超时：shell-owned fixture ready`，未到任何长时断言，无法判定为 Android、网络或业务超时。移动 HTTP 空闲释放、持续/新 WebSocket、断线群任务与大编辑耗时仍待验，1C 结果只作历史基线。冻结前仅补了 runner 的脱敏启动检查点、归属 PID 与日志索引，未重跑。
- 已准备临时私有 TLS 的旧基线源码 → 候选宿主 → 旧基线源码续期用例。[同根移动对照](verification-mobile-rollback.md)记载制品和运行方式。生产旧/新包使用同一真实 cpolar 来源的设备续期另列待验。
- **1D Android 两轮未通过。** 首轮 ADB 返回的 AVD 名带 CR，原身份核对超时，解析已改为去掉行尾空白。第二轮在恢复源夹具原有受信 HTTPS 入口和设备时失败，未取得 Android 本轮图。桌面 RC4 的同根截图已取得，历史 1C Android 图仍只作历史记录。冻结前只补 Android runner 的检查点、隔离根、归属 PID 及布尔判据，未重跑。

## 交接清单

| 任务 | 当前判定 |
| --- | --- |
| 1.1 发布与清单 | 已完成。RC4 构建与静态负例均有记录。 |
| 1.2 运行身份与锁 | 部分。合成布局的三 profile 和 RC4 实际 daily/test 已有各自证据。外部端点、同根第二实例与发布 dev 项按最终实测核销。 |
| 1.3 VM service | 已完成。RC4 验开启态，同生产 kernel 的 RC2 验关闭态。宿主版本区别见上文。 |
| 关停超时取证 | 受控桌面正负例有真实 dump。RC4 自检正常退出；未触发真实 RC4 发布壳自检的超时取证路径。 |
| 2.1 监督职责 | 部分。Ready/业务 ping、Job 交接和同包 CLI 关停已有证据。本轮按实际故障和所属树退出证据计入。 |
| 2.2 独立发布运行 | 本机只读制品的正常壳与自检均通过。独立净机待验。 |
| 2.3 长时运行 | 1D 夹具就绪超时，长时断言尚未执行。 |
| 2.4 前版 → RC4 → 前版 | 同根配置、会话、实际工具结果和旧附件读写通过。正式包原移动设备续期待验。 |
| 2.5 两端 GUI | 桌面 RC4 已验证同根 CLI 操作和原生截图。Android 同端操作截图待验。 |

## 19:27 补验（2026-12-12，香港时间）

14:08 的交接基线保留。以下区分原 1.2.0-rc.4 实证与后续版本的替代覆盖。

- 同包 dev 入口使用原始 RC4、独立根和同包 CLI，确认 profile、根和就绪。结合上文 daily/test 身份与三种布局检查，补齐运行身份。端口占用时宿主 21108 绑定失败并退出 1，未起 worker，外部监听保持，CLI 拒绝错误端点并退出 3。同根锁已持有时宿主 76584 已绑定但未就绪，worker 84304 和宿主退出，原锁仍在。两项均使用含空格和中文的临时根，哨兵未变，未生成数据库，进程和监听释放。[冲突及监督记录](evidence/supervision.json)
- 原始 RC4 受控业务阻塞时，业务进程 81008 连续 4 次 ping 失败，壳确认假死，采集 worker dump 并恢复为 89812。关停前另保留宿主 77912 和 worker 81008 的 dump。清理后解析线程流及进程标识，分别为 40 和 7 线程。二进制保留在本机 `%TEMP%/AliasAgent-shutdown-dhelvhkw.rvr/`。[恢复后窗口](evidence/desktop-recovered.png)与阶段五恢复后均为空会话首页，画面一致，进程身份见各自记录。原自检正常退出，未诱发自检入口的超时。未把业务卡顿当作宿主和 worker 各自异常退出全覆盖。
- 长时与双端在后续原生候选取得[分版本证据](../2026-12-13-finish-native-core-migration/verification.md)。1.6.0-rc.3 测试副本实测 181 秒、断线续期、任务对账及大编辑，1.6.0-rc.2 同根桌面与手机列表可见。原 1D 的 过渡版业务进程 未在该组中运行，保留原制品欠项，不再重复后续已完成的操作。
- 2.2 的本机部分已完成，独立净机单列待验。正式 cpolar 设备跨旧包 → 候选 → 旧包续期未验证，不以本机 TLS 夹具替代。

## 12 月 12 日晚补验（香港时间）

本节更新上面的待验状态。[分组测量和转储校验](evidence/legacy-supplement.json)保留哈希、进程和请求记录。未纳入二进制转储或设备凭据。

### 自检、监督与清理

- 20:48 用 RC4 隔离副本，保持原壳 DLL、Rust 宿主和 VM。唯一的故障注入是从 96b3bcf 编译测试 kernel，限制在 test 管道模式，正常入口返回后额外等待 32 秒。初次把合成用户目录放在测试父目录内，预检正确拒绝，未启动核心。拆开目录后，壳 28200 的 ping、静态页、关停应答成功。15 秒未退出后报告 selftest-first 并按预期自检失败，退出 1。清理后仍能读取本机 selftest-hold/temp/AliasAgent-shutdown-0zajo2dk.mps 下宿主 94720 的 38 线程与 worker 81308 的 7 线程。两个 MDMP 的 MiscInfo、ThreadList、哈希与进程归属已核对，端口 49536 释放。
- 20:59 的进程级独立验收直接加载原 RC4 发布 DLL 的 LaunchLayout、CoreLauncher、CoreReadinessProbe 和 JobObject。首轮在取得 worker 身份前遍历到了已退出的短命进程，跳出且未注入故障。恢复时改按 VM 映像和 Job 归属选定进程。两项均先验证本次启动身份、保存目标转储，再只中断一个进程。宿主 69768 异常退出时 worker 70764 退出。worker 72872 异常退出时宿主 57112 报告异常退出。两个 Job 均为空，59092 和 62631 可重新绑定，原数据锁可独占重取，未出现替代核心。此项没有打开故障窗口，订阅前后崩溃处理、业务超时后恢复清除旧错误另外由壳组件测试覆盖。
- 正常关停误报归因于验收驱动直接停止核心，详见[关停修正和复验](../2026-12-13-finish-native-core-migration/verification.md)。发布目录未原地更改。

### 长时断线与大编辑

受控组合使用源码桌面壳、RC4 原宿主、VM、CLI 和隔离 TLS 的 旧核心 测试 kernel。生产身份与只读安装目录由前面的独立测试覆盖。原驱动 2.5 秒就绪探测不能覆盖同包 CLI 在本机约 5 秒的调用，补验改为分阶段记录窗口、父子关系、监听、CLI 应答。

- 20:30 首轮网关按是否有 read_file 区分角色，误把也能读取的值班成员当成复核员。该轮群断言作废。另一个独立单聊实际发出 edit_file 后，握手 8 ms，初始业务应答 2 ms，随后三次监控握手各 1 ms，RPC 均超时，心跳停更 19,097 ms。20:31:13 保存进程 64816 的假死转储，关停超时后分别保存 46620 和 64816 的转储。20:31:20 监控恢复，替换为 28700 和 21600。原文件 24,000 行逐字节未变，无编辑结果，**旧版大编辑未通过**。不能从心跳判断具体阻塞函数。首次清理因重启后身份改变而拒绝继续发旧请求，已回收该窗口及所属进程，另核对四个端口和锁释放。新版原生编辑成功的记录独立计算。
- 20:39–20:44 给值班成员显式空工具集，只补群任务和长驻连接。观察 181,014 ms，18 次心跳最高 4 ms，首请求和 keep-alive 空闲分别在 120,005 与 120,017 ms 释放，新 HTTPS 与新 WS 均成功。断开另一路移动连接后仅重试失败成员，续期重连，发送 7c258dc1-9cdf-45b0-b889-c2580ce19b45 在 CLI 和移动协议各有同一条用户消息和两份交付，复核员只读一次。首次回执保留 failed，重试后群任务为 completed。撤销后 WS 关闭码 4003，续期 401。[桌面两份交付](evidence/readback/desktop-retry.png)

### 回退和真实界面

1. 旧基线 f783056 源码夹具 → RC4 宿主与 旧核心 夹具 → 旧基线夹具，同一隔离根和 TLS 来源，三段均通过健康挑战和同一会话读回。设备初次授权 204，两次切换均拒绝旧会话 401、原设备续期 204，各进程退出 0。此项补足[隔离续期](verification-mobile-rollback.md)，未使用真实公网 cpolar。
2. 20:45–20:47，同根沿用 RC5 的群 2e88f155-0614-4497-b53d-2800e6950bbd、发送 8cc4b517-9f91-4e1e-8f24-6c52b4ce6cb3、序号 679。RC4 的同包 CLI 按原 ID 查群任务，Android APK 1.0.0 在原 AVD 的 WS 101 后经本轮授权的 ADB 打开群，读到 AA-5027。使用原 RC4 宿主、Web、VM 和测试配对 kernel。确认模拟器及其辅助进程退出后，完整 RC4 原包桌面 53632 通过 group.task.get 和 workspace.show 读回同一交付。未重新发消息。[Android](evidence/readback/legacy-group.png) · [桌面](evidence/readback/desktop-group.png) · [CLI 和 ADB](evidence/readback/readback.jsonl) · [制品和截图哈希](evidence/readback/facts.json)
3. 无 SDK 的独立 Windows x64 环境与生产 cpolar 原设备跨真实版本续期依然待验。已运行的 cpolar 属于另一个应用，未切换其域名或修改其配置。
