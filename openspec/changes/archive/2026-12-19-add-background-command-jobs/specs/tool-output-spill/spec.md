## ADDED Requirements

### Requirement: 运行中的 spill 文件可增量读回

后台 job 的输出 SHALL 在运行中持续流式写入其 spill 文件（不只跑完才写）。`read_spill` SHALL 能读一个**仍在增长**的 spill 文件：返回当前已写入的字节范围，MUST NOT 要求文件已写完。读取运行中文件 SHALL 与读取已完成文件走同一套字节范围/编码校验（不截断多字节字符、只认 spill 目录）。job 结束后该文件 SHALL 是完整输出。

#### Scenario: 运行中可读已写部分
- **WHEN** 一个后台 job 正在产出输出，`read_spill` 读其 spill 文件
- **THEN** SHALL 返回当前已写入的字节，不报错、不要求 job 结束

#### Scenario: 结束后是完整输出
- **WHEN** job 结束后再读同一 spill 文件全文
- **THEN** SHALL 等于该 job 的完整输出字节（与同步落盘同一套写入规则）
## MODIFIED Requirements

### Requirement: 工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）

`run_command` 每条流 SHALL 在运行中持续写入独立文件，预览只覆盖已写部分，终态保留完整原始字节。`web_fetch` 的**正文**与 `load_skill` 的**文件内容**在产生文本输出时 SHALL 先把**完整输出**写到一个 spill 文件，写成功之后才决定怎么交付给模型。**写盘失败时的交付方式见「写盘失败必须可见」那条**（输出不超过预览阈值 ⇒ 仍然直接内联全文），本句不覆盖那条豁免。

> **适用范围**：本能力在 `run_command`、`web_fetch` 与 `load_skill` 上实现。"落盘 + 拼形状"的统一入口是 `spill::shape_stream`（内部调 `spill::write_for_context` 落盘），后台输出复用相同的预览格式与路径生成规则；落盘调用点分别在 `sidecar/src/command_tool.cpp`、`sidecar/src/web_fetch.cpp`（web_fetch 侧的形状集中在包装函数 `web_fetch_shape_success_result` 内、由两个成功出口各调一次，见 `web-fetch` 能力与下方"交付形状实现只此一份"）与 `sidecar/src/skill_tool.cpp`。`grep_file` / `read_file` 的迁移**不在本期**、另行立项，它们现在仍按旧路径交付。`web_fetch` 的流名（tag）SHALL 为 `content`，文件形如 `<6 位序号>-content.txt`；`run_command` 的两条流名 `stdout` / `stderr` 不变；`load_skill` 的流名 SHALL 为 `skill`，文件形如 `<6 位序号>-skill.txt`。

- 路径 SHALL 落在 `~/.aliasagent/spill/` 下，**按上下文句柄**分目录（键就是句柄，不是会话 id）。目录名 SHALL 由句柄**无损编码**得到：`[a-z0-9_-]` 原样保留，其余字节（含 A–Z 与 `.`）写成 `%XX`（大写十六进制）；因此两个不同的非空名字 SHALL NOT 落到同一个目录，目录名 SHALL 能唯一还原成原始名字，且 `..` / `.` 这类名字 SHALL NOT 让目录跑出 spill 根目录；
- 文件名 SHALL 含调用序号与流名（`<6 位序号>-<流>.txt`，每条流一个文件），序号 SHALL 在**该上下文内**自增；上下文创建时 SHALL 扫描本目录已有文件的最大序号并从其后继续，进程重启后 SHALL NOT 从 1 重来覆盖旧文件；
- 写入 SHALL NOT 截断、SHALL NOT 改变字节（含末尾换行：写入什么就是什么）；
- **规范化只允许发生在"内联预览"这一步，且必须写进用户文档**：C++ 侧拼给模型的正文会把 CRLF 归一成 LF、把非法 UTF-8 字节换成 U+FFFD（`sanitize_utf8`），而 spill 文件里写的是原始字节。这条转换 SHALL 在 `Docs/user-guide/tools-command.md`、`Docs/user-guide/tools-web.md` 与 `Docs/user-guide/skills.md` 里写明（否则就是静默改动内容），且该文档里写的编码规则与样例 SHALL 与实现一致（由一条用例比对，不是靠人看）；
- 上下文销毁时（`dispose_context`），SHALL 先等待在途调用结束，再清理该上下文的 spill 目录 —— 创建与清理用同一个键（句柄），否则按会话 id 清理会找不到按句柄建的目录；**对应不到上下文的无主目录**（`no-session/`，只可能是旧版本遗留）SHALL 在应用启动时清掉，且 SHALL 在用户文档里写明。

#### Scenario: 小输出也先写盘
- **WHEN** 调用 `run_command` 执行一条输出只有 `ok` 的命令
- **THEN** spill 目录里 SHALL 出现一个文件，其字节与命令 stdout 完全相同（不做换行规范化）

#### Scenario: web_fetch 抓到的正文也先写盘
- **WHEN** 调用 `web_fetch` 抓回一段正文（无论长短）
- **THEN** 本上下文的 spill 目录里 SHALL 出现一个 `<序号>-content.txt`，其字节与抓取返回的完整正文一致（不做换行规范化），且模型可见正文短于阈值时 SHALL 就是这段全文

#### Scenario: load_skill 返回的文件内容也先写盘
- **WHEN** 调用 `load_skill` 加载一段内容（无论长短）
- **THEN** 本上下文的 spill 目录里 SHALL 出现一个 `<序号>-skill.txt`，其字节与切除 frontmatter 后的正文（或附属文件全文）逐字节一致，短内容时模型可见文本 SHALL 就是全文

#### Scenario: 销毁上下文时清理
- **WHEN** 一个产生过 3 次工具输出的上下文被 `dispose_context`
- **THEN** 该上下文的 spill 目录 SHALL 不存在了，别的上下文的 spill 目录 SHALL 不受影响

#### Scenario: 两个名字只在非保留字符上不同时不共用目录
- **WHEN** 两个上下文分别叫 `会话甲` 与 `会话乙`
- **THEN** 它们各自的 spill 目录 SHALL 是两个不同的目录，且目录名能唯一还原成原始名字

#### Scenario: 只差大小写的两个名字不共用目录
- **WHEN** 两个上下文分别叫 `Agent-7` 与 `agent-7`
- **THEN** 它们各自的 spill 目录 SHALL 是两个不同的目录（Windows 文件系统不区分大小写，所以大写字母必须被编码掉）

#### Scenario: 名字里的 `..` 不会跑出根目录
- **WHEN** 上下文名字是 `..`
- **THEN** 它的 spill 目录 SHALL 仍在 spill 根目录之内，`read_spill` 能正常读回它的文件

#### Scenario: 序号按上下文自增
- **WHEN** 上下文 `甲` 先跑一次 `run_command`，上下文 `乙` 再跑一次
- **THEN** 两个上下文各自的第一条输出 SHALL 都叫 `000001-…`（各自的目录里从 1 开始），互不影响

#### Scenario: 同一上下文并发也不会撞序号
- **WHEN** 两个线程在同一句柄上同时执行两条都会产生 spill 的输出（两条 `run_command`，或 `run_command` 与 `web_fetch` 各一）
- **THEN** 两次分配到的序号 SHALL 不同，两份文件 SHALL 分别等于对应的完整输出；不得因原子替换而把后一份盖到前一份上
