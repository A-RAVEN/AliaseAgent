# 1D 发布清单与实例归属验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

## 发布清单

调用 `scripts/test_windows_release.ps1 -ProgramRoot <隔离目录>` 检查九种损坏或不完整布局及两个有效布局。另用 `-ExpectedManifestSha256` 和 `-ExpectedCliSha256` 固定已接收制品的身份后改变清单字节，确认验收入口拒绝。样本只含合成文本及其 SHA-256，验证器未执行其中任何程序。实际结果共 12/12，原始逐项输出在 `build/1d-transport-discovery/manifest-negative-da8ad6cf/results.json`。

| 样本 | 实际结果 |
| --- | --- |
| 20 项完整 Rust 清单 | 接受 |
| 18 项合法旧布局，无 Rust 宿主项 | 接受 |
| Rust 宿主或 旧核心 kernel 文件缺失 | 两种分别拒绝并点名路径 |
| Rust 宿主文件字节与清单哈希不同 | 拒绝并点名宿主 |
| 新布局保留宿主但去掉 `transport` 和 `host` 声明 | 拒绝并要求 Rust 传输声明 |
| 仅清单遗留宿主项，该文件本身不存在 | 以所列宿主文件缺失拒绝 |
| Rust 声明存在但宿主缺少哈希清单记录 | 以缺少必需清单项拒绝 |
| 宿主路径越界，或传输类型为未知值 | 两种分别以传输/宿主字段错误拒绝 |
| 有未列入清单的额外文件 | 拒绝并点名文件 |
| 清单增加空白，期望清单 SHA-256 保持原值 | 以接收制品身份不符拒绝 |

壳端的定向 .NET 测试以 `ReleaseLaunchLayoutTests|RuntimeProfileTests` 过滤，合计 21/21 通过。覆盖旧版直接 旧核心 启动布局、发布 Rust 命令与身份传递、profile 路径隔离，以及 `MalformedRustReleaseFailsPreflight` 的清单、宿主和哈希负例。该组直接调用壳的布局/配置解析器，与上面的 PowerShell 发布验证器覆盖不同入口。发布 test 制品的实际身份可见 [VM service 关闭记录](evidence/packaged-vm-service-disabled.json)。其中记录的 rc.2 清单 SHA-256 为 `342863bd968edf1923b1559bfd5e8e1d826ecc915b94440aaa17c59df5122556`。

## 外部端口与数据锁

| 检查 | 可复用证据与范围 |
| --- | --- |
| 目标端口已被占用 | [1A 本机监听验收](../2026-12-11-introduce-rust-local-listener/verification.md)记录 Rust bind 冲突时退出 1。现有 `web/e2e/rust_listener_lifecycle.mjs` 的实际测试在拒绝外来启动后再向原进程发 ping 并核对原 launchId；[1C 最终回归](../2026-12-12-host-paired-mobile-transport-in-rust/evidence/final-transport-regression.json)保留了该生命周期套件结果。两者均为隔离 Rust 传输证据。 |
| 外部端点能回应但不属于本次启动 | 壳单测 `ExistingCoreCannotSatisfyReadinessOrReceiveShutdown` 用模拟 WS 对照，断言端口预检拒绝且未发送消息；强制进入探测和停机发送器时，错误 launchId 只收到两次 ping，没收到 shutdown。此处记录测试断言；实测用例结果另核。 |
| 数据锁拒绝第二取锁者 | `test/integration/web_core_rpc_test` 的「启动取锁文件；已被占用时显式失败」通过两个锁句柄断言 Windows 第二次获取返回既有冲突错误，释放后再次成功。同文件还在运行核心持有锁时断言第二个锁对象失败。此处记录测试断言；未为本次重复运行核心。 |
| 当前制品持锁、退出释放 | [rc.2 关闭 VM service 的真实进程记录](evidence/packaged-vm-service-disabled.json)通过同包 CLI 确认隔离根，验证业务进程持锁、Rust 为唯一监听者、停机后锁/进程/端口释放。该检查使用同包 Rust 及生产 kernel 直接启动，未验证第二个完整发布壳的冲突拒绝。 |

## 仍待核对

- 正式候选壳向已有端点发送请求的负例有现成单测断言，但本轮无该用例的单独通过记录。1A/1C 的隔离结果和 rc.2 的持锁结果按各自范围引用；最终正式制品的占用端口或同根冲突若未实际执行，仍列待验。
- 正式制品的 daily 同根读写、实际 dev/test 壳启动、回退、净机可搬移性由各自证据记录。这里的静态布局测试只确认其列出的清单检查。

本轮未启动产品、核心或浏览器。
