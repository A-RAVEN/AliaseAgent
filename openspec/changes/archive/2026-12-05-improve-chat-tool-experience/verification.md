# improve-chat-tool-experience 验收记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-05 · Windows · 真实外部 GPTSOL（Codex app-server）与内置 HTTP Agent · 独立测试库与临时工作区。

本文件记录本轮最终读数；tasks.md 全部 14 项已勾。根 `sidecar.dll` 等使用者正常退出核心后同步。

结论：5.1、5.2、5.3 均已通过并勾选；唯一保留的部署动作是根 DLL 同步。

## 结果摘要

| 范围 | 结果 | 关键读数 |
| --- | --- | --- |
| 5.1 外部单聊停止与续发 | 通过 | 首轮生成中 GUI 停止，原会话立即续发成功 |
| 5.1 文件读写、搜索与时间 | 通过 | 笔记.txt → BLUE-314；总结.txt 搜索回读 APPLE-912；时间 2026-12-05 21:18:53 +08:00 |
| 5.1 轮次归并与刷新 | 通过 | 答复在上、执行过程一行默认收起；刷新前后 12 次调用 / 3 失败不变 |
| 5.2 两种浏览器运行时 | 通过 | 内置 KIWI-570、外部 LEMON-432；各 4 步；面板实际显示 1280px 宽截图 |
| 5.2 群成员读文件并交卷 | 通过 | 交卷.txt → GRAPE-926；公开区只回标记；SQLite 3 行 |
| 5.2 运行中命令状态 | 通过 | Edge 受控事件：折叠行只一处 `正在执行：run_command` / 1 次调用；组外无「正在生成」，行尾去重；等待答复才显示 `正在生成答复`；退出码到达后失败 0→1 |
| 5.2 命令非零退出 | 通过 | 重开摘要 1 次调用 / 1 失败；卡片 `失败` / `退出码 7`；正文无零字节 spill 路径 |
| 5.2 回归套件 | 通过 | 操作 4/4、布局 29/29、结构化 2/2、命令状态 2/2、群页面 53/53、Web 284/284 |
| 原生 Unicode 专项 | 通过 | 42 断言 / 3 用例 + 真实 旧核心 桥 3 用例全过 |
| C++ 全量 | 通过 | 414 / 414（5406 断言） |
| 静态分析 | 无新增（既有 165） | 9 错误均在未改的 checkpoint 4/5；变更行无新增 |
| OpenSpec | 通过 | `openspec validate --strict` 通过 |
| 5.3 旧核心 全量 | 通过 | 1761 通过 / 7 跳过 / 0 失败（11:20） |
| 5.3 Web 全链 | 通过 | 284 单测（含 5 条运行态折叠）、29 布局、结构化 2、命令 2、53 群、4 操作、生产构建 |

## 5.1 真实外部单聊

### 首轮停止后续发

真实外部 GPTSOL 新会话首轮生成中，在 GUI 点「停止」；随后在**原会话**立即发送下一条，成功接受并继续执行。受控外部取消与历史回归 12/12。

### 文件读写、搜索与时间

同一会话（模板 GPTSOL，隔离临时工作区）先读取 `笔记.txt`，随后执行完整文件任务：

1. 第一轮：`list_dir`、`read_file` 读取 `笔记.txt`，读出 `BLUE-314`。
2. 完整任务轮：`write_file` 写入 `总结.txt`，内容 `PEAR-912`；`edit_file` 改为 `APPLE-912`；`glob_file` / `grep_file` 搜索 `总结.txt`，再把搜索返回的路径交给 `read_file` 回读，得到 `APPLE-912`；`get_current_time` 返回 `2026-12-05 21:18:53 +08:00`。

该任务轮共 12 次工具调用，对应 **12 个唯一 activity.id**（无重复），其中 **3 次失败**（模型尝试失败），界面摘要显示 `执行过程 12 次调用 3 失败`。末尾答复（`APPLE-912` 与时间）在**上**，执行过程入口在**下**，默认收起为一行；展开后可见工具参数与解包后的 MCP 结果。

证据：[file-done.png](evidence/file-done.png) · [file-detail.png](evidence/file-detail.png)

### 数据库与刷新

- SQLite 该会话 **15 行**。
- 活动投影条目共 **24 条**，按 activity.id 去重后为 **12 个唯一活动**。
- 刷新前后核对：仍为 **12 次调用 / 3 失败**，调用顺序与正文相对位置不变。

### 真无参与旧数据缺参

分别验证：

- **真无参**：如 `get_current_time`，展开显示 `（无输入参数）`，折叠摘要显示 `（无输入）`。
- **旧数据缺参**：开始参数没有落库的旧记录显示 `参数信息不可用：此记录没有保存工具开始时的参数（不是确认无参数）。`，不会冒充“无参数”。
- 实时与旧数据两条路径分别检查，有参调用在实时、刷新后及 SQLite 中均为实际路径。

## 5.2 浏览器、命令与群聊

### 两种浏览器运行时

在同一张受控表单（`Audit form`，本机回环地址）上分别执行 4 步：

| 运行时 | 模板 | 步骤 | 实际标记 | 面板 |
| --- | --- | --- | --- | --- |
| 内置 | `general` | `browser_navigate` → `browser_type` → `browser_click` → `browser_snapshot` | KIWI-570 | 可打开，实际显示 1280px 宽截图 |
| 外部 Codex | GPTSOL | `mcp:aliasagent/browser_*` 同四步 | LEMON-432 | 四张卡均可打开，实际显示 1280px 宽截图 |

两轮各回读自己的标记，面板截图未串到另一实例。SQLite 活动投影 **8 条**，按 activity.id 去重后 **4 个唯一活动**。

证据：[localbr-browser.png](evidence/localbr-browser.png) · [br-browser.png](evidence/br-browser.png)

### 群成员读文件并交卷

混合群中选外部成员「外部核对」为发言人，在输入框按 `Enter` 发送点名指令；成员读取 `交卷.txt`，公开交卷只回标记 `GRAPE-926`。

成员视图（私有过程）显示 `mcp:aliasagent/read_file`，参数 `{"path":"交卷.txt"}`，MCP 结果解包为 `1 GRAPE-926`；公开时间线只显示 `GRAPE-926`，没有私有工具行。读取过程留在私有区，交卷结果作为公开 assistant 行进入公开时间线，两边不混。SQLite 3 行：

- `public` user；
- `private-to-author` assistant，含 1 个工具；
- `public` assistant，无工具。

证据：[group-private.png](evidence/group-private.png) · [group-public.png](evidence/group-public.png)

第一次直接点名时，提示词要求成员调用 `group_react`，被拒绝。该轮是**关闭自发反应、只选 speaker（无 `@`）的定向普通轮**，不是反应轮；按规格该类普通轮不注入 `group_react`，因此这是正常结果，不是群聊故障。随后按定向普通轮的公开回复完成交卷。

### 运行中命令状态

Edge 受控事件（非真实模型）：工具组折叠行只显示一处 `正在执行：run_command` 与 `1 次调用`；组外没有「正在生成」，行尾状态已去重。只有工具全部结束、等待答复时才显示 `正在生成答复`。命令结束并收到退出码 7 后，同一轮失败计数从 0 变为 1。证据：[running-command.png](evidence/running-command.png)。

### 命令非零退出

真实 `exit 7` 重新打开同一会话后：

- 轮次摘要显示 **1 次调用 / 1 失败**；
- 卡片显示 `失败` 与 `退出码 7`，详情为 `命令状态：非零退出（退出码 7）`；
- 结果正文显示 `(no output)` 与 `[exit code: 7]`，不再出现 stdout/stderr 的 0 字节 spill 引用路径。

证据：[neg-verified.png](evidence/neg-verified.png)

### 图片读取与放大

真实内置 `read_image` 读取 `badge.png`（PNG、64×64、181 字节、纯红），模型回答为单一纯红色块；展开结果中的缩略图成功放大。证据：[img-verified.png](evidence/img-verified.png)。

### Web 与回归读数

本轮已核对的套件读数：

| 套件 | 读数 |
| --- | --- |
| 单聊 / 群聊操作（真实 Edge 注入场景） | 4/4 |
| 布局 | 29/29 |
| 群页面 | 53/53 |
| 结构化结果 + 9 次回放 | 2/2 |
| 命令状态 | 2/2 |
| 长历史卷动锚点 | 3648 px 不动 |
| 外部取消与历史 | 12/12 |
| 真实图片权限（含归属） | 6/6 |
| Web 单元 | 284/284（含新增 5 条运行态折叠回归） |
| 生产构建 | 通过 |
| 旧核心 Codex 专项 | 19 |
| MCP stdio 单文件 | 10/10 |
| 真实 DLL 与新鲜度 | 21/21 |
| 文档守卫 | 16 |

内置与 Codex 的回归、真实 GUI 证据见上面的文件 / 浏览器 / 群聊截图。`npm run test:all` 全链通过；以上与运行中状态、`exit 7`、图片放大合起来构成本轮 5.2 的依据。

## 原生、Unicode 与静态验证

- **Unicode 专项**：42 断言 / 3 用例全过；真实 旧核心 桥接 3 用例全过。测试进程从隔离的 `stage/sidecar.dll` 加载。
- **C++ 全量**：414 / 414（5406 断言）全过；此前 PowerShell 7 `Line |` 与 5.1 格式差异的旧断言已修并复跑通过。
- **静态分析**：原版命令（见迁移前记录） 最终 165 诊断；其中 9 个 error 全部位于本次未修改的 `test/checkpoint_4_verify`、`test/checkpoint_5_verify`；本次变更行没有新增诊断。受触及文件里的两条提醒是外部进程测试既有第 1 行与第 131 行。
- **DLL**：最新完整 DLL 已放 `sidecar/build/windows/Debug/sidecar.dll`，与实测 DLL 的 SHA256 相同；工程根 `sidecar.dll` 仍被正在运行的核心锁住。Windows 桌面该实例没有被关闭；用户退出核心后可运行 `scripts/sync_sidecar_dll.ps1` 同步工程根再启动。
- **OpenSpec**：`openspec validate --strict` 通过。

## 5.3 文档同步与最终验收

已同步：

- `Docs/user-guide/chat.md`：Enter / Shift+Enter / 输入法、停止与发送失败、web 按轮执行过程中的当前动作与等待时的 `正在生成答复`。
- `Docs/user-guide/web-core-shim.md`：按轮执行过程（运行中 `正在执行：<工具名>` / 调用数；等待答复才显示 `正在生成答复`；失败数随后增加）、停止与续发、发送失败保留草稿、无参与旧数据缺参、命令状态与图片缩略图。
- `Docs/user-guide/group-chat.md`：Enter 发送与输入法、空群加人焦点、成员私有工具详情、关闭态只选 speaker 的定向轮不注入 `group_react`；两条输入提示按 `界面文案（web）：「…」` 与实现逐字一致。
- `Docs/user-guide/tools-command.md`：非零退出在协议层仍算完成、在 web 卡片和轮次摘要里按失败显示；0 字节的 stdout/stderr 不生成 spill 引用路径；运行中折叠行显示 `正在执行：run_command` / `1 次调用`，退出码到达后失败数 0→1。
- `Docs/user-guide/tools-file.md`：`read_image` 缩略图可点开放大。
- `Docs/known-bugs.md`：在 2026-12-05 原 GUI 工单旁追加复测状态（含 `exit 7`、图片放大与回归套件读数），保留原报告与根 DLL 旧读数。
- `tasks.md`：全部 14 项已勾。

最终验收补齐：

- **旧虚拟机 全量**：原版命令（见迁移前记录） → `11:20 +1761 ~7: All tests passed!`（1761 通过、7 跳过、0 失败）。
- **Web 全链**：`npm run test:all` 通过；284 单测（含新增 5 条运行态折叠回归）、29 布局、结构化 2、命令 2、53 群、4 操作、生产构建。

C++ 414/414、静态 165 既有、OpenSpec `--strict` 见「原生、Unicode 与静态验证」。

**部署说明（不改变验收结论）**：根 `sidecar.dll` 仍被正在运行的核心锁定；本轮未关闭 Windows 桌面实例。使用者正常退出核心后运行 `scripts/sync_sidecar_dll.ps1`，把 `sidecar/build/windows/Debug/sidecar.dll`（与实测 DLL SHA256 相同）同步到工程根再启动。

## 证据

- [file-done.png](evidence/file-done.png)：答复在上、`执行过程 12 次调用 3 失败` 默认收起。
- [file-detail.png](evidence/file-detail.png)：展开后的 `read_file` 参数与 `BLUE-314`。
- [localbr-browser.png](evidence/localbr-browser.png)：内置 KIWI-570 与 1280px 宽截图面板。
- [br-browser.png](evidence/br-browser.png)：外部 LEMON-432 与四张卡的「看页面」入口。
- [group-private.png](evidence/group-private.png)：成员私有区的 `read_file` / 交卷.txt / GRAPE-926。
- [group-public.png](evidence/group-public.png)：公开区只显示 GRAPE-926。
- [neg-verified.png](evidence/neg-verified.png)：`exit 7` 重开后摘要 1 次调用 / 1 失败、卡片 `失败` / `退出码 7`。
- [img-verified.png](evidence/img-verified.png)：64×64 图片展开并放大。
- [running-command.png](evidence/running-command.png)：Edge 受控事件中折叠行只一处 `正在执行：run_command` / 1 次调用，组外无「正在生成」。
- 原始缺陷与复现步骤：[工具与聊天界面验收记录](../../../../Docs/tool-gui-audit-2026-12-05.md)。

## 归档核验（2026-12-05）

五份主规格新增七条要求、修订一条。逐条对照归档的增量规格后，八条正文均一致，其余要求正文保持原样。

| 主规格校验 | 归档前 | 归档后 |
| --- | --- | --- |
| `openspec validate --specs` | 70 通过，0 失败 | 70 通过，0 失败 |
| `openspec validate --specs --strict` | 42 通过，28 失败 | 42 通过，28 失败 |

严格模式的 28 份失败规格逐份核对了诊断级别和内容，均与归档前相同。
