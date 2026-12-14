# 统一群模型实施记录

依赖顺序为先合入 enforce-group-task-authorization，再合入本 change。保留 simplify-session-and-template-creation 对创建界面布局的安排。

| 入口 | 实施边界 |
|---|---|
| store/sessions、members、prompts、database | 顶层创建、增删、转让、工作区、快照、旧库身份 |
| chat/group、group_execution、chat/ledger、chat/work | 同一发送的派工、步骤、授权和终态 |
| chat/model/projection、fold、speech、external/delivery、resources | 网关、压缩、主动读取、外部线程及附件可见范围 |
| CLI、App、GroupView、protocol | 旧请求重放、单人模板、邀请、群主修复及多人入口 |

## 升级前对照

使用独立根 `%TEMP%\aliasagent-unified\aliasagent-test-work`，从已验收的四组 v25 副本开始。群场景保留原任务和授权事件。旧版没有单聊样本，使用 Windows Debug 和 CLI 新建一次真实单聊，未重跑旧工作。备份为同级 `v25.db`。旧受控 v21 库中另有缺模板、长历史和子运行，可用于迁移检查。

[构建](evidence/baseline-build.json) · [进程树](evidence/old-tree.json) · [创建](evidence/create-old.json) · [会话](evidence/old.json) · [发送](evidence/old-send.json) · [回执](evidence/old-answer.json) · [桌面](evidence/old.png)

模板 warehouse，网关 deepseek/deepseek-flash。用户消息 74，工具回合 75，回复 76。首次 message.query 缺 pageSize 被 -32602 拒绝，未重复发送，停机后直接核对原数据库。壳退出 0，49173 释放。实际授权前旧单聊不具备成员身份，历史记录不补造认领。

## 2026-12-14 执行与验收

基线提交 `10f3aa6`。运行环境为 Windows Debug 壳、Rust 核心、真实网关和已有 Android 配对验收入口。所有用户会话操作都用 AliasAgent CLI。仓库内的协议样例只做静态检查。没有使用浏览器操作、鼠标、ADB 输入或专用模拟聊天器。

### 存储及回退

- v25 到 v26 在原有备份与迁移事务内完成。迁移前已有 76 条消息、8 位群成员、4 项工作、17 个工作事件、14 项权限审计、4 条群任务和 5 条发送回执。逐字段对比均保留。消息排除有意转换的 author 和 visibility 两列，另查原群主的工具回合 75 已私有化、最终回复 76 保持公开。SQLite quick_check 通过，外键异常及未结清工作均为零。见[数据库对照](evidence/migration-check.json)和[原工具记录](evidence/compact-old.json)。
- 用账户原有模板 warehouse，升级后原单聊仍为 `6eb8d76e-1ab3-4644-8369-5e8f2d15eaa5`。初始群主 `3c7f81bb-4491-5b17-a692-47341d3400e2`，迁移成员用确定性标识映射回同一生成图片目录。新邀请的成员不继承旧目录。真实库没有旧摘要，摘要、依赖、子运行、失效模板、外部线程游标和中断恢复用 Rust 组件用例检查。
- v25 备份位于 `backups/v25-63c30eff-5d75-4c72-9400-bef83595ff9f/aliasagent.db`。复制到独立根 `%TEMP%/aliasagent-unified/rollback/aliasagent-test-work`，[哈希相同](evidence/rollback-sha.json)。首次启动旧核心时缺少旧目录的 sidecar 指针，进程在监听前退出，保留[启动报错](evidence/rollback-error.txt)。只补齐原 build/dev-native 后，旧核心正常打开原 single 会话，[旧回执](evidence/rollback-status.json)仍为 74，未再次提交工作。[回退窗口](evidence/rollback.png)
- 在该副本通过旧 CLI 建立空群和无群主多人群，然后用新版打开。两者均[标记为需修复](evidence/repair-needed.json)，发送遭[拒绝](evidence/denied-missing.txt)。空群用 group.member.add 增加第一人，多人群用 group.update 指定在册成员，[两者恢复](evidence/repair-result.json)。[修复提示](evidence/repair.png)

### 真实会话

| 操作 | 观测 | 证据 |
|---|---|---|
| 关闭自发反应，用 agent.send 续聊 | 77，1 次模型请求，正确回答「雾岚73」 | [请求](evidence/continue.json) · [响应](evidence/continue-result.json) · [桌面](evidence/continued.png) |
| 在同一次发送里发布、自领、写文件并核验 | 79，两轮，11 次请求。写入首次被 execution_permission_required 拦截，发布与认领分别对应步骤 -1 和 -2，随后 write_file 成功一次，交付并确认 done。读回 solo.txt 为青柏42 | [请求](evidence/solo.json) · [链](evidence/solo-chain.json) · [执行审计](evidence/migration-check.json) · [文件哈希](evidence/solo-sha.json) |
| 邀请乙，用 group.send 点名 | 加入边界 94，首次收到 95。乙能读共享文件，未见旧代号。乙提议的工作没有获批，收尾为 rejected / not_approved，未执行 | [加入](evidence/invite.json) · [发言](evidence/arrival-chain.json) · [工作](evidence/arrival-work.json) |
| 加人后重放 | 旧 agent.send 和新跨接口重放分别仍为 74、77，冲突载荷和多人新 agent.send 均被拒绝 | [旧](evidence/replay-old.json) · [跨接口](evidence/replay-cross.json) · [冲突](evidence/denied-conflict.txt) · [多人](evidence/denied-multi.txt) |
| 转让给乙，先尝试移除群主，再移除原群主 | 移除现任群主被拒。退回单人后，乙仍无法获得旧代号。重启后旧发送 103 保持原回执 | [转让](evidence/transfer.png) · [拒绝](evidence/denied-owner.txt) · [移除](evidence/back-to-one.json) · [重启](evidence/restart-replay.json) |
| 新建群，设一轮上限 | 105，工作与群链均为 failed / round_cap，没有生成 cap.txt | [建群](evidence/create.json) · [工作](evidence/cap-work.json) · [群链](evidence/cap-chain.json) · [桌面](evidence/cap.png) |
| session.create 建单人群，再用 group.send 发言 | 112，1 次模型请求。无效模板被拒，原模板仍可用，图片能力为 false。另一条单人私有提示词快照可按 sessionId 读取 | [创建](evidence/legacy-created.json) · [模板拒绝](evidence/denied-template.txt) · [能力](evidence/capability.json) · [快照](evidence/snapshot-check.json) · [回执](evidence/direct-task.json) |

CLI 使用 `aliasagent --profile test --port 49173 call <方法>`，JSON 走标准输入。先用 group.view 取 capturedAt，再用 context.detail 核对实际 messages。原成员 27 条输入中含原用户消息和旧代号。乙初次为 9 条，转让后为 14 条，两次均不含该代号、原提示或创建文件的用户要求。见[原成员](evidence/owner-projection.json)、[乙](evidence/b-projection.json)、[换任后](evidence/promotion-projection.json)。实际请求原文、数据库、日志、备份及工作区保留在本机 `%TEMP%/aliasagent-unified`。仓库只记录必要字段，不包含连接凭据。旧工具结果较短，message.query 直接返回内容，无 detailRef，长工具详情另有分页组件测试。

### 双端来源及清理

- Windows 复用同一可见窗口，用 workspace.show 导航，capture_windows_release_window.ps1 只读采集。见[迁移构建](evidence/new-build.json)、[进程](evidence/new-tree.json)、[单人输入区构建](evidence/final-build.json)、[进程](evidence/final-tree.json)、[详情兼容补充构建](evidence/detail-build.json)和[原记录](evidence/history.png)。
- Android 使用原配对 APK、rustmobile 5558、测试端口 55224，同数据根串行验收。脚本 android_paired_acceptance.mjs 使用 --stage2 --network-ready --group-receipts=unified，经 CLI 查 group.task.get 再 workspace.show，非交互截图。第一次覆盖[换任后](evidence/android-after-transfer.png)及[一轮上限](evidence/android-cap.png)，[进程、发送 ID 与构建哈希](evidence/groups.jsonl)。单人模板选择器完成后，单独核对新增的 112，[桌面](evidence/direct.png)与[Android](evidence/android-direct.png)相同，[操作标识](evidence/android-direct.json)。两次 Android 入口均退出 0。详情兼容补丁仅改读取和 CLI 说明，未重新截图 Android。
- 每组先盘点实例，先前已有 Edge 和 Magpie 保留。Windows 独立验收壳正常退出 0，首次回退失败的独立错误窗口经进程身份核对后关闭。最后复核无 AliasAgent、配对测试核心、模拟器进程或 ADB 设备，49173、55224、5558、5559、19445、19466 均无监听。

### 回归与边界

- cargo test --offline --locked --bins，CLI 5 项、核心 157 项通过。另显式指定 ALIASAGENT_TEST_GATEWAY_DLL 运行 2 项网关测试均通过。补入旧摘要依赖断言后该项通过。兼容工具详情和 prompt.snapshot 调整后，存储层 19 项通过，二进制构建成功。
- TypeScript 类型检查、桌面及配对 Web 构建通过。最后一组前端组件与协议测试 47 项通过。早期失败涉及旧建群参数、无群主及同一步自领的旧测试前提，对应项已修复并复验。旧脚本的直接建群调用已改成带 owner 的调用，修改过的 mjs 通过 node --check，管理脚本通过 Python 语法检查。没有执行历史浏览器自动化。
- 实际网关仅覆盖 warehouse。无真实 Codex 外部账户续接和支持图片的真实模型发送样本，外部目录校验、沙箱拒绝、游标恢复、图片权限与失败保留草稿按组件证据计。未新增远程权限。父子群、跨群参与和历史补发留给后续 change。
- 2026-12-14 先合入群聊工作授权规格，再合入统一会话规格，两个 change 均已归档。
