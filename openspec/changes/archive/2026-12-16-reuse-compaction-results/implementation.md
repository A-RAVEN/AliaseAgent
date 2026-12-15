# 分段复用与成员身份验证

2026-12-15 至 16 日，基线 bf94aac。Windows 上使用 AliasAgent 管理 CLI、测试数据根和普通网关。原始请求与回执保留在 %TEMP%/aliasagent-calibration，数据根为该目录下的 aliasagent-test-usage。首次升级由 v28 生成独立备份 v28-973dc219-de55-49a0-b6de-efab1a299958。除既有用户 Edge 外，开始时未发现运行中的应用、独立核心、模拟器、验收浏览器、ADB 或网关。

## 实际改动

- 成员摘要接受 Markdown。核心从该批可见作者和子摘要标记生成别名，校验明确的行首标记，再用已有身份元数据保存。参考内容不提供本人证据。旧格式节点仍按原证明读取。无法确认的归属保留原料。必要时纠正请求只带问题标记与可核对的代号。
- SQLite v29 新增 compaction_parts，保存私有中间结果及校验和。键包含稳定作用域、层级、原料、引用、实际提示、网关、模型和版本。复用时复查作用域与校验和，再做相同的解析和取小。只有完整节点经过已有来源校验和事务发布才进入投影。缓存写入与调用关联，统计在 context.usage.list 原尝试的 compaction 下。不会把命中伪造成网关请求。
- 同一会话的同一成员只允许一个生成流程运行，前台未达到等待与容量条件时可直接发送。等待后重读已发布树。新消息仍可替换空闲定时器。删除会话可取消在途工作，私有分段随会话级联删除。
- 选段、生成与局部纠正沿用已有网关。取消和网络失败不会记录为成功。截断保留拆分决定，沿安全边界分段。无收益 L1 不取代原文，L2 沿用原拼接规则。窗口百分比、严格超阈、原文和 L1 各自的累计方式未变。

## 真实长会话

群 6542d3be-31ba-4bfe-bae5-a9afd1c045f0，成员 d70a9c4c-6a38-4eeb-98a8-5976bb35493e。复用 ledger 模板，field / deepseek/deepseek-flash，窗口 128000，T 1280，W 96000。实际操作为 group.create、group.send、group.task.get、context.usage.list、group.view 与 workspace.show。用户素材为独立合成的港口调度清单、承诺与更正。未重跑旧业务样本。

[开群到第四批](evidence/before.json)、[重启追加与追问](evidence/after.json)、[修复后读回](evidence/recovery.json)共 16 个不同 attemptId。10 次主请求，5 次 L1 和 1 次 L2。按实际出站 bodySha256 去重，6 次摘要载荷全部不同，共 35345 个输入 token。6 次均完成，未发生格式重发。已发布节点按原树复用，分段缓存计数为 0，分段命中由下方故障注入单独验证。

| 序号 | clientSendId | 用途 | 载荷 SHA-256 前 12 位 | 输入 / 输出 |
| --- | --- | --- | --- | --- |
| 84 | reuse-manifest | L1 | 4cc65c56b9d8 | 5251 / 294 |
| 87 | reuse-second | L1 | 2556d118b3b2 | 5620 / 433 |
| 90 | reuse-third | L1 | 73f4c6f287d4 | 6178 / 440 |
| 92 | reuse-fourth | L1 | 5731c473064f | 5376 / 329 |
| 93 | reuse-fourth | L2 | c1df301368b4 | 3532 / 838 |
| 95 | reuse-new-material | L1 | f3c3ac73854d | 9388 / 513 |

1. 首批记录含 110 件，随后更正截止时间。87 开始后 94 毫秒，88 追加红色封签，88 先结束，87 继续完成。两个请求的上传和结束时间均保留，未见取消或重发。
2. 前四份 L1 实测输出 294 + 433 + 440 + 329 = 1496，超过 T 即触发 93。重开后对比原 12 个尝试 ID 无缺失。新增 165 条辅助记录只产生一次新 L1。追问 96 读到两层摘要，[快照计量](evidence/after-view.json)为 L2 334、L1 217、原文 79。答对 QL-771、杜衡、FR-601 至 FR-710、周五十七点、R-807、两份样品与退件独立核算。
3. 发现行首多了一层列表符号，初版解析将六行作者标记作为字面文本保留。补充列表解析和有来源依据的本地恢复后，用原数据根读取原节点。97 仅发送主请求，六处全部变成“你”，逐行对照其余正文一致，见[前后片段](evidence/markers.json)。此处只恢复经过校验的 Markdown 节点，未改写历史正文。

旧[验证组](../2026-12-16-calibrate-gateway-context-usage/evidence/validation.json)的 16 次摘要有 7 次复用相同载荷出站，重复输入 33138 token。新组为 0 / 6。内容和长度不同，不能据此推算固定节省率。不同请求包含共同参考材料，整包指纹去重不等于不再发送相同前缀。

## 协议与组件验证

在现有 Rust 测试和 DLL 回环用例内扩展。命令按 cargo test --locked --offline --bins 和对应过滤器运行，协议组额外启用 --include-ignored 及 ALIASAGENT_TEST_GATEWAY_DLL 指向本地 Release sidecar。

- build/usage-reuse-identity.log 的规则、迁移、身份、阈值等 16 项通过。一个原提示末尾断言失败，调整提示拼接顺序，保留原作者归属约束。build/usage-reuse-resume.log 的 4 项通过，含该断言、既有流式网关、工具安全边界与第三段故障。
- 第三段 HTTP 400 前，前两段已持久化，可见节点 0。关闭并重开数据库后仅第三段重发。共 4 次请求，前两段各命中一次，后两次指纹相同且分别失败、成功。主机计量不含分段原文。
- build/usage-reuse-recover.log 的 2 项通过。无收益 L2 第二次直接用缓存和可信子段，回环服务已退出且总请求仍为 1。持有生成锁时，低于等待条件的前台不阻塞，另一生成等待释放。另覆盖列表、英文、引语、代码及未知标记。
- build/usage-reuse-truncate.log 通过。父请求截断后生成左右两段，共 3 次出站。相同输入再处理为 0 次。只编辑右段时新父输入仍触发截断，左段命中，右段重算，共增加 2 次。5 次出站指纹均不同。截断重试、局部标记修正及真实断网的发生率未在生产上游测量。

## 双端和清理

[首次构建](evidence/build.json)的桌面壳、两核心、Magpie 分别为 45696、38192 / 40092、27600。[第四批桌面](evidence/pc-before-reopen.png)后退出，再用同一构建重开，分别为 41776、9492 / 42040、29052，取得[追问桌面](evidence/pc-readback.png)。[修复构建](evidence/normalized-build.json)分别为 46576、29156 / 45728、7228，取得[最终桌面](evidence/pc-recovered.png)。均由 capture_windows_release_window.ps1 只读采集真实窗口。三组壳均退出 0，各组结束核对已启动进程退出，49174 和 3425 释放。

桌面关闭后用已有 android_paired_acceptance.mjs 复用[同一回执](evidence/receipts.json)。[配对构建](evidence/mobile-build.json)使用 rc.7 host 和 CLI、mobile-fixture worker 及 paired-acceptance Web。host 43124、worker 10512、模拟器 5692、APK 1838、ADB 44480。配对端只读查看上次请求，未重新发送对话。[Android](evidence/android-restored.png)与最后一次桌面读数均为 327 + 216 + 175 = 718，本地合计 2865，网关回报 5112。见[配对记录](evidence/groups.jsonl)与[清理报告](evidence/cleanup.json)。核对 5037、5558、5559、55224、19466、19445 全部释放，恢复原回执文件和普通调试核心。手机未取证实时后台进度条。

OpenSpec 全量严格校验 97 项通过，git diff --check 通过。

## 限制

已保存分段的复用依赖原料、边界、身份和参考仍然相同。模型已计费但结果未落库、底层引用被改写、分段边界改变或切换模型，仍可能产生新的请求。失效分段按指纹隔离，当前随会话清理，长会话会增加数据库占用。摘要仍可能遗漏事实。
