# 阶段五验收记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-12，香港时间。17:05 接手，18:37 提交主体实现 `56186b5`，19:23:33 提交兼容修复与验收工具 `e2f6e5b`，提前结束开发。19:31 开发冻结，19:56:44 总截止。下列 JSON 中的时间戳带 Z 时为 UTC。

**当前结论**　阶段五已切换原生默认构建并退役仓库内的旧核心与桌面框架。RC6 已完成本机验证，详见[退役及验收记录](retirement.md)。未覆盖正式安装，净机与生产隧道验收独立保留。

**RC5 当时结论**　原生 Windows 候选能独立运行。继续保留显式 `-NativeRust`，未切换默认构建，未安装或发布。没有在无 SDK 的干净 Windows 主机验收。不同版本按实际参与的断言记账，不能把下列结果相加当作 RC5 全量复测。

## 1. 制品和兼容合同

- 候选目录 `build/stage5-release/AliasAgent-1.6.0-rc.5-win-x64`。清单记录 531 个文件，Rust 宿主与独立 worker 同一构建，管理 CLI 为 Rust，保留 C# 桌面壳、Web、C++ sidecar 以及可选工具脚本。Web 和依赖沿用已核验的 1.5.0-rc.1 资产，单独更新 sidecar。启动工作目录为仓库外独立临时目录，PATH 仅 System32。产品配置和真实用户数据未作为夹具。
- RC5 桌面 PID 32624、宿主 80700、业务 93248，端口 54115。模块快照显示 worker 加载同包 sidecar，未发现 旧虚拟机。清单、监听、哈希和进程树见[运行清单](evidence/runtime.json)。RC3 另在含中文及空格的只读副本执行，先证明根和 core 子目录拒绝写入，再读回 33,554,432 字节附件并核对摘要，最后恢复权限。
- 发布验证脚本额外检查桌面 DLL、运行配置和依赖清单。在独立副本逐个构造缺少 worker、CLI、sidecar、网页入口、清单缺桌面运行配置、混入内核、宿主哈希错误，7 个均按对应原因拒绝并已清理。[拒绝记录](evidence/inventory.json)
- 使用阶段零的原始协议断言，原生适配只负责识别制品、起停和记录，不改断言。RC5 隔离协议回归通过单聊文本 → read_file → 文本、两成员派工、重连去重、重启读回及两成员压缩投影。4 次顺序启动均记录宿主退出 0、worker 退出和监听释放。协议测试独立于产品 CLI、GUI 证据。
- 分批运行 [63 项业务和 5 项 CLI 定向单测](evidence/components.json)，按测试全名去重。另有桌面壳定向测试两批 20 和 3 项通过。覆盖未来版本库拒绝、失败回退、写入期间路径防护、旧配置补齐与非法修改、进程活动归属、请求去重与可选工具可用性等。没有重跑不受影响的完整套件。

## 2. 产品 CLI 与桌面

同一隔离根 `%TEMP%/stage5-native-obGu81/.aliasagent-dev`。每轮共用一个真实桌面窗口，产品操作使用同包 CLI。截图由 CLI 的 workspace.show 定位后只读采集。[逐次请求索引](evidence/cli.json)按 launch 下标对应构建和进程，request、response 为摘要，id 和 send 为会话和发送标识。共 154 次 CLI 进程调用，其中 4 次来自回退版本，包含就绪、关停和预期拒绝。原生版本累计触达公开目录全部 58 个方法，56 个在该根有成功返回。debug.stall 在未启用时拒绝，另在受控监督测试触发。browser.screenshot 只验证无会话错误，未验真实浏览器成功截图。方法覆盖不表示所有参数组合和外部服务都已通过。

| 制品 | 操作与结果 | 原图 |
| --- | --- | --- |
| 1.6.0-rc.1 → rc.2 | 旧库来自阶段四已关闭的快照。RC1 读文件失败，原 DLL 混用分隔符的路径加载返回 Windows 126，规范化同一路径成功。RC2 修正路径和工作目录传参。保留旧失败回执，原会话新发送成功，图片与文本、工具、引用预览和取消通过。 | [单聊](evidence/desktop-single.png) |
| rc.2 → 1.5.0-rc.1 → rc.2 | 指定协调员派工，复核员调用工具。旧包读回原群和新写入的回执、任务与消息。两次竞争重试只启动一次模型，结束步骤后旧重试未生效。 | [群交付](evidence/desktop-group.png) · [重试](evidence/desktop-retry.png) |
| rc.3 | 只读发布目录，从同一群标识读回既有记录。 | [只读运行](evidence/desktop-readonly.png) |
| rc.4 | 受控模型返回 PNG，核对生成附件、2,451 字符工具详情和文本、工具、工具、文本四段顺序。相同图片在工具结果和正文各出现一次，保留为显示问题。 | [工具与图片](evidence/desktop-image.png) |
| rc.5 | 保留旧群原始序号，已存 16 条消息和 18 条摘要的基准哈希一致。当前数据库最大行号 34，原群新发送序号 35。协调员与复核员的模型输入均有对应身份锚，群视图保留快照。复核员沿用了历史工具结果，本次不计作新读文件。 | [升级后交付](evidence/desktop-upgrade.png) |

[业务检查和原标识](evidence/checks.json)包含管理、取消、预览、竞争重试、图像和旧库读回。另在 rc.2 使用已安装的 Codex App Server、真实 MCP read_file 和本地模拟 Responses 服务，宿主重启前后各读取一次，续接同一 Codex 线程。没有使用商业模型作为该断言的依据。

## 3. 双端同根和网络

实际 Android APK 1.0.0 在 AVD 5558 前台运行，未使用输入注入。两次 Android 验收与中间的 Windows 桌面按顺序使用 `%TEMP%/aliasagent-advanced-preview-n6Bk4l/data`。桌面使用原始 1.6.0-rc.2，Android 的电脑侧用同版宿主与 CLI 和仅供测试的配对 worker、隔离 TLS 入口。无公网映射。两次均收到 WebSocket 101 且清理通过。

1. [手机创建后列表](evidence/android-list.png)显示「分工与待办 37096f58」和「原生单聊核对 15c03ee0」。第一次压缩断言早于结果，保留当时记录并依原 CLI 日志恢复标识。
2. [桌面群正文](evidence/desktop-paired.png)用群 `3b3ab592-4f97-40e3-b7ec-3a2cd57ad3c1` 的发送 `2abc91a5-d877-46e8-b4eb-a92868e25dc5` 核对。同包桌面窗口 6304。[桌面来源](evidence/desktopPair.json)
3. [手机重连列表](evidence/android-resumed.png)显示「重连核对 4349cbb8」。继续使用原设备和原群，追加下一轮，投影视角恢复。原会话 `4349cbb8-c2d9-4e98-8fd3-bfd33abb2a47` 的改名可见。[配对及命令行记录](evidence/paired.json)

这一轮只证明会话列表和改名同步。[该轮图片哈希](evidence/screenshots.json)。后续 RC5 正文证据见下文。

## 4. 长时与监督

- rc.3 的隔离 TLS 副本以专用测试构建替换宿主和 worker，清单哈希单列。持续 181,018 ms，18 次心跳最高 1 ms。首请求空闲 120,011 ms、keep-alive 空闲 120,009 ms 后释放，新连接可用。断线期间重试失败成员，成功成员仅一次读文件。续期后双端按发送 ID 核对两份交付各一条，撤销后连接关闭 4003、续期 401。[断线任务](evidence/desktop-disconnect.png)
- 原发送回执保留首次失败，显式重试后任务状态为 completed，原版 send_receipt 也只结算 accepted 回执。首次合并测试中 edit_file 因没有先读取被拒，整体 passed 为 false。只补测编辑部分，读文件后替换 24,000 处，握手 5 ms、业务响应 2 ms，输出哈希和恢复通过。[编辑结果](evidence/desktop-edit.png) · [两次独立记录](evidence/long.json)
- rc.4 自检连续两次关停退出 0。端口冲突在绑定前退出，数据锁冲突在就绪前退出，没有改写占位文件或创建数据库。初始探针误把 conhost 算为业务进程，改按同包映像路径确认后只补原生部分。受控假死时宿主握手仍通，连续三次业务 ping 失败，心跳滞后 3,765 ms。取证后 worker 从 16096 更换为 77032。首次观察过早发起清理，补验等待壳明确记录恢复成功。[故障与关停 dump 摘要](evidence/supervision.json) · [恢复后的空窗口](evidence/desktop-recovered.png)。二进制 dump 保留在本机，不入库。

## 5. RC5 双端正文与浏览器补验

12 月 12 日 20:11–20:21，沿用第 3 节隔离根和原设备。手机是 Android 1.0.0 真 APK（AVD 5558，PID 1826）。电脑侧使用 RC5 同包宿主、Web 和 CLI，业务进程为单独编译的 mobile-fixture 测试构建，私有 TLS 的 WS 升级为 101。按本轮授权，仅用 ADB 在前台 APK 内导航、展开和滚动，操作前核对窗口和 PID，截图用 screencap。模拟器及延迟退出的辅助进程全部退出后，用原始 RC5 桌面壳 29892 和同包业务进程读回。没有直写数据库、注入网页脚本或连接公网。

| 操作与判据 | 证据 |
| --- | --- |
| 旧单聊 f5f3f794，发送 d0fea057，序号 670。CLI 的 send.status 和 message.query 读回已完成、工具和图片。界面可见图片、工具前后的文字及真实读文件结果。 | [桌面](evidence/android-readback/desktop-single.png) · [手机折叠](evidence/android-readback/single.png) · [展开工具](evidence/android-readback/single-image.png) |
| 旧群 44ebb335 与 3b3ab592 的任务完成。读回群设置与成员。已重启的旧会话没有实时快照，未当成上下文恢复通过。 | [群信息](evidence/android-readback/group-panel.png) · [群正文](evidence/android-readback/group.png) · [群主](evidence/android-readback/owner.png) · [成员](evidence/android-readback/member.png) |
| CLI 新建群 2e88f155-0614-4497-b53d-2800e6950bbd，指定协调员为群主，点名核对员。发送 8cc4b517-9f91-4e1e-8f24-6c52b4ce6cb3，序号 679。受控网关要求执行真实 browser_navigate，拿到网页编号 AA-5027 后交付。两个界面和 CLI 结果一致。 | [桌面](evidence/android-readback/desktop-group.png) · [手机](evidence/android-readback/browser-group.png) · [成员身份](evidence/android-readback/browser-members.png) |
| 公开工具摘要只展示成员、工具和状态。成员视图可展开 URL、页面结果。对已有浏览器会话调用 browser.screenshot，得到 1280 × 720、22,111 字节 JPEG。 | [公开摘要](evidence/android-readback/group-tools.png) · [成员概览](evidence/android-readback/browser-member.png) · [私有结果](evidence/android-readback/browser-result.png) · [页面截图](evidence/android-readback/browser.jpg) |

[请求与图像校验](evidence/android-readback/browser-proof.json) · [原设备操作记录](evidence/android-readback/readback.jsonl) · [制品、PID、截图哈希](evidence/android-readback/facts.json)。操作记录还含中间导航帧的哈希，仓库只保留上表原图。此处验证产品工具执行和会话读回，模型由本地网关夹具控制。

## 6. “核心已退出”误报与发布状态

20:21、20:43、20:47 的三次错误页对应桌面验收收尾。脚本直接调用 core.shutdown，核心退出 0 时窗口还在 WindowShown，壳的退出标记未置位，触发 CoreUnexpectedExit。修改后的桌面验收脚本通过仅显式 dev/test 支持的 --exit-stdin 向本次启动的壳发送 exit 加壳 PID。壳走托盘退出流程，未修改正常用户的崩溃判断。旧制品不识别此开关，使用这些脚本前需构建新壳。

20:55 仅在 RC5 隔离副本替换桌面 DLL 并更新其清单哈希。按原群、发送和数据根重新核对收尾。窗口 25012 先进入 Stopping，核心 19052 与壳退出 0，Job 为空，端口 55240 已释放，未出现错误页或强杀。选项、心跳恢复和崩溃订阅测试 5/5 通过。[退出前窗口](evidence/android-readback/desktop-exit.png) · [前后日志](evidence/android-readback/exit-check.json)

截至 RC5 默认构建未切换。无 SDK 净机、生产 cpolar 原设备跨真实版本续期仍待验。隔离续期、自检超时和旧核心 大编辑失败分开见[阶段一补记](../2026-12-13-ship-rust-transport-in-windows-shell/phase1-handoff.md)。
