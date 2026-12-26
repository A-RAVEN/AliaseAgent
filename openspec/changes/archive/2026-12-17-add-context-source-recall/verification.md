# 保留原文和摘要回查验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> **2026-12-17 复审更正。** 保留已有群聊及保留态证据。长页、来源有效性、超预算事务、解除读回和完整投影成本待补（R1、R2、F3–F5）。见[统一修复与验收](../2026-12-19-resolve-archive-review-findings/acceptance.md)。以下为原始记录。

2026-12-17（香港时间）。[CLI 请求、结果与账本摘录](evidence/cli.json) · [构建、资源、截图哈希和清理](evidence/build.json)。完整现场留在本机 build/ux-recovery-1217/recall-results 与 recall-restart，未上传个人配置或原始上下文。

## 在同一份真实群记录上验证

复用[压缩模板实验](../2026-12-17-configure-compaction-templates/implementation.md)的 test 根 %TEMP%/aliasagent-calibration/aliasagent-test-usage。群 41ed6bd5-6935-4c82-a50d-e71cd07e76e0，林舟 2ca0eb85-6f23-484d-af04-db61ed6b6f09。field / deepseek/deepseek-flash，51200 窗口，虚构档案。沿用现成的 L1、L2、配对设备和模型配置，不重复制造历史。仅在本测试根为「现场记录」临时启用回查，工作验证时启用反应链，结束后两项均恢复原值。第 106 条保留状态留在隔离根用于重启查证。

- 通过现有 CLI 的 message.query、context.retention.get 取得第 106 条及正文指纹。context.retention.set 返回版本 1，基本开销和保留预估 545 tokens。第一次 recall-1217-pin 到达投影后报 HTTP 0，网关无监听，模型请求数为 0。只恢复原配置所指的 127.0.0.1:3425 Magpie serve，原内容换新发送 ID 后成功。服务 PID 34252 已关闭。
- 以下全文出现次数由 context.detail.messages 对照实际原话统计。group.view 提供占用。没有将模型声称自己看到的内容当作证据。

| clientSendId | 版本 | 逐字正文 | L1 / L2 | 本地估算 / 实测输入 | 截图 |
| --- | --- | --- | --- | --- | --- |
| recall-1217-up | 1 | 1 | 0 / 197 | 4439 / 11272 | [保留](evidence/pc-pin.png) |
| recall-1217-off | 2 | 0 | 0 / 197 | 4435 / 11199 | [解除](evidence/pc-off.png) |
| recall-1217-persist | 3 | 1 | 206 / 457 | 4930 / 12210 | [重启前基线](evidence/pc-persist.png) |

这些主请求没有工具续轮校准，本地估算低于实际输入。不同轮的历史、工具目录和摘要不同，不能用两行总计之差估算单条消息的成本。

- 首个 L2 的 4 页按 messageId 和 offsetBytes 对接，完整重建 106–111 共 6 条公开正文，逐条与 message.query 相等。后续 L1 的 137–140 只返回 137、138。将首个引用交给同群沈月、另一个群的群主均收到相同的 context_source_unavailable。CLI 的退出码均为 4。
- recall-1217-read 通过默认工作授权，林舟发布并另轮认领工作 W9e51d726-4259-44c7-a058-20c484cb4454，read_context_source 的工具记录为 done。续轮实际请求含历史标签和首屏原话，第 138 条逐字摘录原句。验收时首次 confirm 附加不受支持的 message 被 work_message_unavailable 拒绝，模型自行更正，141 记录 done，最终 all_passed。最后一次续轮预算估算 16576，实测 16690。工具回传正文经过 JSON 编码，单独检查，不计作强制保留。
- 三条 lo=112 的 invalid_summary_speaker 是重复复核旧候选。账本 117 对应 ct-batch-4，unsafe_tag、firstMarkerKind=self、reuseCount=3。128–144 没有对该失败指纹重新请求，139 为切分，140–142 为其他 L1，143 为 L2，四条新摘要均通过校验。错误候选没有替换原料。是否进一步减少同一无效候选的重复本地校验可单独评估。
- 关闭桌面后在配对 Android 上重开同根数据库。group.task.get 对齐 userSeq=144、completed、no_members，group.view 验证 snapshot 为空且 lastUsage 的 attemptId、分项和摘要版本与桌面对齐。之后再用桌面 CLI 读回版本 3、相同的三条引用和相同的第 106 条原文。

## 界面与边界

桌面单实例，桌面壳挂接告警监听器，Rust debug 及本次 Web，49174，窗口 6558574。通过 workspace.show 定位群和成员，无交互采集。桌面与 Android 串行，前一个实例、验收辅助进程和端口释放后才启动下一个。两次桌面退出码 0，无告警。

Android 用 1.7.1-rc.1 验收包的主机与 CLI、本次 mobile-fixture 工作进程、已配对的 rustmobile 模拟器和隔离域名。首张[生产网页截图](evidence/android-production-web.png)只到列表，App.tsx 在普通远程模式关闭 workspace.show。保留该证据，唯一变化是重新构建同一份网页为 paired-acceptance。[验收网页截图](evidence/android-paired.png)显示林舟、第 106 条原话、解除入口和 3 份摘要来源，已与 PC 逐项比对。两次报告均已核实进程和监听释放，原网页目录和回执已恢复。未打开日用正式版。

CLI 没有书签弹窗、点击解除或展开某一页的导航目标。这些交互由组件测试覆盖。双端 GUI 只验上述实际可见结果，手机未独立执行写入，也未在真实手机或公网域名重做。首轮未取得截图的结果不代替界面验收。

## 回归与回退

- Rust 覆盖 v30 备份后升级至 v31、异常迁移回滚、WAL、重开、关系幂等和批量原子性、迟到写入、失效与同名重入、L1/L2 证明、循环、断链、私有行、长文本跨页、授权与预算。旧的 CLI 离线契约断言漏记 workspace.inspect，已一并更正。
- 近期、L1、L2 及移除可选 L2 后均仅保留一份全文。超限用例最初使用 4 万字，目录窗口 128000 优先于模板 8192，因此实际可以容纳。仅将原文增至超过实际窗口，验证了预检差额与发出前拒绝。500000 与 1000000 窗口均维持严格超过阈值才上卷。
- Web 83 项群聊和来源测试通过，追加的 1 项书签入口测试通过。TypeScript、普通构建和配对验收构建通过。
- 可解除保留并从模板移除工具。旧版读库前应退出应用，保留现有根，用升级前备份在独立根恢复。不要下调数据库版本号。解除不会使已发送的内容消失。
