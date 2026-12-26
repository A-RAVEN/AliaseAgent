# 大批量编辑时的本机连接测量

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

独立 Windows `test` profile 使用环回网关，先以真实 `read_file` 记录文件版本，再调用真实 `edit_file` 替换合成文件。脚本在编辑事件后新建 TCP、建立 WebSocket，并分别通过新旧 WebSocket 请求 `core.ping`，通过已有连接请求 `template.list`。两种入口均报告编辑完成，并逐字节核对所有替换。原 UI 事故顺序没有浏览器事件跟踪，本对照验证与之吻合的机制。

下表是编辑调用事件后约 110 毫秒发出的同轮请求。

| 入口 | 替换次数 / 文件字节 | 新 TCP | 新 WebSocket 握手 | 新连接握手后的 `core.ping` | 已有连接 `core.ping` | `template.list` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 原核心源码 | 6,000 / 222,000 | 2 ms | 12,206 ms | 25 ms | 12,204 ms | 12,221 ms |
| Rust + 过渡版业务进程 | 6,000 / 222,000 | 3 ms | 4 ms | 10,429 ms | 10,425 ms | 10,426 ms |
| Rust + 过渡版业务进程 | 12,000 / 444,000 | 3 ms | 4 ms | 45,684 ms | 45,687 ms | 45,687 ms |

Rust 的 12,000 次用例在后两轮仍于 4–5 ms 完成 WebSocket 握手，但已有连接的业务应答仍等待约 44.7 s 和 39.7 s，三轮最终在近乎同一时间取得业务应答。原核心源码另一次 24,000 次观测触及脚本的 165 s ping 期限，此运行未证实编辑完成。

用下方入库命令复跑 6,000 次，两端均再次完成和核对全文件。编辑事件后约 110 ms 发起的采样，旧核心 握手 9,868 ms、已有连接 ping 9,894 ms。Rust 握手 4 ms、已有连接 ping 11,793 ms。

从仓库根目录运行同一份[探针](../../../../../web/e2e/edit_heartbeat_probe.mjs)。候选命令的三个实参分别为 Rust 宿主、旧虚拟机 和生产 worker kernel 的本机路径。每个样本创建自己的临时 profile，日志仅输出合成编辑次数、状态与时序。

```powershell
$env:EDIT_TEST_COUNTS = '6000'
node web/e2e/edit_heartbeat_probe.mjs
$env:EDIT_TEST_COUNTS = '6000,12000'
node web/e2e/edit_heartbeat_probe.mjs $rustHost $LegacyVm $workerKernel
```

`edit_file` 在工作区写锁内直接进入同步 FFI。原生代码每次计算命中行号都从文件头扫描，先计算差异段并构建完整 JSON，最终才执行 1 MiB 展示预算。省略显示时，原生计算已经发生，旧核心 业务 isolate 在 FFI 返回前无法服务 JSON-RPC。Rust 入口可在同一时间握手，既有和新连接的业务请求随后都经管道交给 旧核心。TCP 在两个版本都能完成，故单一 TCP 探测无法说明业务进程可响应。[旧核心 工具分派](../../../../../lib/services/app_tool_executor#L165) · [同步 FFI](../../../../../lib/services/sidecar_bridge#L832) · [原生逐行扫描](../../../../../sidecar/src/tools.cpp#L1006) · [原生差异构建与大小分支](../../../../../sidecar/src/tools.cpp#L1320) · [Rust WebSocket 转发](../../../../../rust/core-host/src/bridge.rs#L310)

Web 每 15 s 发一次业务 `core.ping`，等待期限 5 s，超时拒绝待处理请求并发起重连。重连通过业务 ping 后状态切回已连接，但成功刷新模板和恢复会话没有清除之前的连接错误。Windows 壳另设 3 s 健康探测期限。[Web 心跳](../../../../../web/src/protocol.ts#L534) · [模板刷新](../../../../../web/src/App.tsx#L382) · [会话恢复](../../../../../web/src/App.tsx#L948) · [连接状态恢复](../../../../../web/src/App.tsx#L1026) · [壳健康配置](../../../../../shell/AliasAgent.Desktop/CoreHealthConfig.cs#L21)

阶段 1 验收保留入口存活和业务失应答的区分，并登记此基线共有风险。阶段 2 的普通网关工具执行应把同步工具计算移出业务循环，保留原侧车 `Context` 的读取版本与工作区写入顺序，同时以行号索引和生成中的差异预算控制原生成本。若首个发布里程碑要求此规模持续响应，可提前独立修正原生计算并复跑本探针。前端另行修复连接恢复时的提示，按相应请求成功清除过期提示并保留无关错误。
