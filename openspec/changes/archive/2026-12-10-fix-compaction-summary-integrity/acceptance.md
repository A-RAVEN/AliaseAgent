# 摘要完整性验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-10 在 Windows 开发环境执行。25 个 旧界面框架 测试文件共 187 项通过，其中 14 项是本次完整性集成用例。原生 SSE 解析器 29 项测试、138 个断言通过。网关验收使用本地 HTTP 服务和真实开发 DLL；会话恢复使用临时 SQLite 文件和可控模型回包。外部模型的摘要质量留在请求预算 change 验收。

| 场景 | 实际核对结果 |
|---|---|
| 1–2 和 5–6 两侧各有 L1 | 连续两次发送及关闭重开后的第三次发送均记录 `raw3=1 raw4=1`，先后顺序正确。换成其他成员独有的 3–4 后，可以生成 1–6 的 L2，私有内容没有出现在该成员请求里。 |
| 正常结束、长度截断、意外断流 | 在真实 DLL → 旧核心 摘要器路径分别回放三组 SSE，两级都接受完整的 `end_turn` 加结束事件。两级均拒绝 `max_tokens` 后收到 `[DONE]`，以及 `end_turn` 后缺少结束事件直接 EOF。另从聊天出站请求和重开的数据库核对，两种拒绝情形均未复用残文。 |
| 前文参考 | 捕获到实际摘要请求中的 `TRUSTED-REFERENCE`，未包含 `LEGACY-REFERENCE`。只有未验证候选时，参考块整个省略。修改参考来源后，依赖它的新 L1 和 L2 在数据库重开后仍为失效状态。 |
| 成员独立恢复 | 公共消息更新后，A 在当前会话读到新内容。随后重开，由 B 发送，其出站请求和摘要输入均排除了过期内容，A 的已验证节点仍可读回。更新 A 的私有工具结果时，B 保留原节点 ID。 |
| 旧库与局部重建 | 从含两名成员旧节点和附件引用的 v19 临时数据库升级至 v20，首条重建写入成功后注入失败。重开后复用已成功节点并完成剩余重建，原消息行与附件引用相同。混合新旧夹具只重建序号 1、2、3、4，5–6 节点仍为原 ID 3。 |
| 写入失败与抢占 | 注入 SQLite 写失败后，本轮和重开后的请求仍包含原文。前台发送抢占正在等待模型回复的后台折叠后，即使后台成功回包，数据库版本计数与节点数也没有推进，下次发送不含迟到文本。 |

## 复验命令

在仓库根目录的 PowerShell 执行。开发原生 DLL 以 `build/dev-native/current.txt` 指向的版本为准，本次核对了该 DLL 与构建产物的 SHA-256 一致。

```powershell
cmake --build sidecar/build/windows --config Debug --target sidecar_tests sidecar
& ./scripts/sync_sidecar_dll.ps1
& ./sidecar/build/windows/Debug/sidecar_tests.exe '[sse_parser]'

$unit = 'compaction_engine','compaction_take_smaller','summary_reference','model_summary_provider','model_summary_provider_group','summary_handle','seam_selector','group_view_loader','group_view_budget','database_migration','session_owner_member','session_parallel_flag'
$integration = 'summary_integrity','agent_runtime_real_bridge','compaction_no_drop','compaction_projection','background_fold','group_compaction_projection','compaction_member_scope','delete_session_round','summary_node_repository','summary_node_member_scope','schema_migration','send_receipt_rpc','workspace_prompt'
$tests = @($unit | ForEach-Object { "test/unit/${_}_test" })
$tests += @($integration | ForEach-Object { "test/integration/${_}_test" })
历史窗口测试 --no-pub --reporter expanded @tests
```

本机运行输出保存在 `旧工具缓存/summary-integrity-acceptance.log` 和 `旧工具缓存/summary-integrity-sse.log`。原文缺口、截断和重开断言同时用于核对 README 链接到的《上下文压缩》指南。
