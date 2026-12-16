# 外部执行器 Codex 和 Antigravity

模板通过 Provider 名字选择执行器。每次运行启动独立进程，下一轮通过原生会话 ID 恢复。模板和聊天历史继续由 AliasAgent 管理。

## 使用 Antigravity CLI

1. 从 [Google 官方页面](https://antigravity.google/cli) 安装 agy。在主机终端运行 `agy --version` 和 `agy acp --help`，再运行 `agy` 登录。桌面版的安装路径不能代替 CLI。详见 [Google ACP 说明](https://antigravity.google/docs/ide/extensions/acp/)。
2. 选择「本地 Antigravity」，或在 Providers 页添加 Antigravity 并填写命令。模型目录和档位取自 CLI 当前账号。目录不可用时仍可手输 ID。
3. 在隔离工作区试用。单聊可自主读写、运行命令并同意当前轮的一次性权限请求。CLI 自带权限和钩子仍可能生效。发送会使用账号额度，工具可能访问网络或改写文件。停止不会撤销已完成的操作。
4. 应用工具通过 HTTP MCP 提供。群聊使用独立目录的自定义主 Agent，原生工具列表留空，应用桥随 ACP 会话注入。当前管理 CLI 的 `session.create` 创建单成员群，同样遵守群工作授权。请在模板中勾选需要的应用工具。已用 Windows agy 1.5.30 验证读文件、读图、认领后写入和命令执行，以及任务结束后的写入拒绝。其他版本请先在隔离工作区验证。
5. 登录失败先在终端确认 CLI 身份。握手或桥接失败请检查版本、命令和网络。确认原会话已丢失时用当前可见上下文重建，其他错误保留绑定。重发前先检查已执行的副作用。缺少用量不代表免费。
6. 显式读图可用 `read_image`。应用生图使用所选网关，原生图片需要可读取的完成结果或文件引用，两者可用性分别判断。

## 使用 Codex

有两种等价方式：

1. **Providers 页**（推荐）：侧栏「设置」→「Providers」→「新增」，把「类型」选成 **Codex**。此时不再显示网关地址与密钥，改为显示：
   - **命令**（可选）：Codex CLI 的路径；留空 = 自动发现。
   - **启动超时 / 关闭超时**（可选，毫秒）。
2. **手改配置文件** `~/.aliasagent/config.json`：在 `providers` 下给某个条目写 `"kind": "codex"`。完整键表与 JSON 示例见 [配置项](configuration.md) 的「Codex 型 Provider（外部 harness）」一节。

模板仍然这样引用它：

```json
{
  "agent_types": {
    "codex-writer": {
      "provider": "codex-local",
      "model": "gpt-6.2-sol",
      "thinking_effort": "high",
      "system_prompt": "你是一名严谨的技术写作者。"
    }
  }
}
```

## 前置条件

- 本机需要安装 **Codex CLI**。由 Codex 自己管理当前环境的独立登录。
- CLI **不一定**在 `PATH` 里。应用按下面的**自动发现链**逐个找，每个候选都要 `--version` 成功才采纳：
  1. Codex provider 条目里显式写的 `command`（**显式优先**）；
  2. `PATH`；
  3. MSIX 商店包（按包名现查安装位置，再找 `app\resources\codex.exe`）；
  4. npm 全局安装；
  5. 版本管理器（Volta / fnm / scoop 等）的 shim。
- MSIX 商店包的安装路径**随商店更新变化**，应用每次启动**现解析**，不会写死某个版本目录。想指定自己的安装路径，就在 **Codex provider 条目**的 `command` 里写绝对路径。
- 如果自动发现链全部落空，错误里会点名「试过的位置」并提示你到 Codex provider 的 `command` 里显式指定。

## 怎么创建与使用

Windows 桌面版会自动检测本机 Codex。全新配置可以在首启页点「使用本地 Codex」建立默认模板。已有配置时，在「设置 → Agent 模板 → 添加模板」的「执行方式」中选「本地 Codex」，填写模板名即可保存。模型留空时由 Codex 选择，也可指定模型。这个入口不需要创建 Provider。

### 首次登录和独立存储

AliasAgent 创建的 Codex 会话保存在当前数据根的 `codex` 子目录。日常版和开发版各自登录一次，同一版本的所有成员共用该登录，每位成员有自己的线程。模型缓存和新生成的图片也在独立目录中。旧单聊可继续打开。测试夹具不继承桌面凭据。

如果提示独立 Codex 尚未登录，在 PowerShell 中运行下列命令。开发版将 `.aliasagent` 改为 `.aliasagent-dev`。有自定义数据根时使用提示中的完整路径。若找不到 codex，可用安装的 codex.exe 绝对路径替代。

```powershell
$previousHome = $env:CODEX_HOME
try {
    $env:CODEX_HOME = Join-Path $HOME '.aliasagent\codex'
    New-Item -ItemType Directory -Path $env:CODEX_HOME -Force | Out-Null
    codex login
} finally {
    $env:CODEX_HOME = $previousHome
}
```

登录后回到群里重试。请勿复制桌面的 auth.json。独立目录可能包含登录凭据和原始会话，请妥善保管。需要自定义模型服务时在独立目录配置 Codex，桌面插件和配置不会自动导入。[Codex 官方认证说明](https://developers.openai.com/codex/auth/)

### 已有线程

旧成员下次发言时才核对它绑定的线程 ID、旧索引、原始路径与创建方。核对成功后，应用通过独立副本续聊。只有回复成功并保存进度、原件仍未变化时，才请求 Codex 归档原件。没有继续使用的旧线程可能仍显示在桌面侧栏。无法核对的记录保留原件，线程不可用时仍按已有规则从当前可见聊天重建。用户自己创建的线程不在迁移范围内。回退版本请保留独立目录，旧程序可能无法接续新版线程。

Codex 不弹出人工审批窗口。每次启动或恢复会话，AliasAgent 只为本轮通过自身 MCP 桥提供的工具逐项配置 Codex 审批。工具仍需通过应用的成员身份和工作授权检查。比如群成员可以用 `group_react` 提交回复，但没有认领工作时，即使模板勾选了 `write_file` 也不能写文件。此设置不改动其他 MCP 服务、Codex 原生沙箱或你的全局配置。

如需指定其他可执行文件或配置进程超时，可以使用自定义 Provider。

1. 在 **Providers** 页新建一个 Codex provider（或者手改配置写 `kind`）。
2. 保存后应用会自动探测一次 **Codex 模型目录**。也可以点该 provider 行的「探测」重试。
3. 到 **Templates** 页用它建模板：
   - **模型** 从 Codex 模型目录的下拉里选；
   - **思考强度** 来自所选模型支持的档位，默认预选该模型的默认档位；
   - **工具勾选与内置同语义**：勾选哪些应用工具（文件 / 命令 / browser 四件套 /
     `spawn_subagent` 等），Codex 进程经 MCP 桥就能用哪些；模板没勾的不会出现在它的
     工具清单里。成员编辑面板里的「工具子集」还能在这里的基础上继续收紧。
   - 输入模态、上下文窗口、压缩阈值控件**隐藏**（这些由 Codex 自己管，保存时原样保留、
     不参与执行）。
   - 目录探测失败时，模型退回**自由文本**输入，界面会显示一行可见提示；保存仍可用。
4. 单聊直接用这个模板；群聊里把成员模板设成它。
5. 群聊语义与内置成员**完全一致**：自发反应、`@成员` 强制、群主路由、串行 / 并行都照常。区别只在执行者：外部成员的一轮由 Codex 进程跑。

## 工具面（与内置成员完全对齐）

外部成员和内置成员拥有**同一套应用工具与同一份勾选语义**（2026-12-05 用户裁定）：

- **工具目录与勾选**：模板的「工具」勾选决定 Codex 进程能看到哪些应用工具——browser
  四件套、文件工具、`run_command`、`spawn_subagent` 等，与内置成员是同一份目录。
  成员编辑面板的「工具子集」还能继续收紧（与内置同语义）。
- **执行在哪**：应用工具经 **MCP 桥**转发到本产品的 sidecar 执行（与内置同一个执行
  入口），结果文本与截断标记原样返回给 Codex；执行错误回一行可读原因 + 重调提示，
  不会静默吞错。
- **单聊也注入桥**：单聊会话的 Codex 进程同样能调用模板勾选的应用工具；单聊没有
  `group_react` / `group_route` 这类交卷工具（那是群聊语义）。
- **群内执行**需要支持逐轮禁用环境的 App Server。群成员通过 AliasAgent MCP 调用 `group_work` 认领工作，文件与命令工具受[群任务授权](../group-work-authorization.md)约束。独立单聊不受这项改动影响。
- **无需人工逐次审批**。授权后的应用工具仍以应用用户权限执行，已发生的操作没有自动撤销。

## 外部成员当群主

外部成员可以像内置成员一样被设为**群主**（2026-12-05 用户裁定；「不能当群主」是旧版
助手自造的缩水，已废除）：

- 群主合并轮在外部 runner 上执行：turn 输入带**路由纪律段**（与内置同一语义）与
  **群名册**，Codex 用 `group_route` 工具交卷（三字段 `{pass, message, members}`，
  与内置逐字一致）。
- 交卷纪律与普通反应轮同款：非法调用回一行错误（可改正重试）、首个合法调用闩锁、
  turn 结束没交卷会追加「请以 group_route 收尾。」的提醒 turn（无上限）。
- 自我提名过滤、空白不敏感名单匹配、波次屏障、轮数预算全部由组服务按内置同一条路径
  执行，不因群主是外部成员而特判。
- 成员设置面板的「设为群主」对外部成员照常可用；群主徽标与路由记录同内置。

## 行为与成本

- **上下文与压缩由 Codex 自己管**：本产品的层级压缩、占用环不作用于它的 native thread；
  应用工具的执行在 sidecar 里完成（工作区边界有效），Codex 自带工具按 Codex 的规则执行。
- **不画占用环**：成员卡没有紧凑环，成员视图不显示本产品的上下文占用拆分；成员视图会显示一句外部说明（上下文由 Codex 原生 thread 管理、thread 丢失后更早的 native 历史不可恢复）。
- **不做本产品的层级压缩**：摘要节点里不会出现外部成员的行；压缩由 Codex 自己决定。
- **进程数与成员数同阶**：每个正在使用的外部成员一个 Codex 进程；成员越多，内存与句柄开销越大。
- **token 计量**：来自 Codex 返回的 usage；Codex 该版本提供时才有，缺失时按 0 显示并留日志，不估算。
- **移除成员 / 删组 / 删会话 / 应用停机**都会回收对应进程，不留孤儿。

## 沉默 / 发言怎么表达

群聊里外部成员用 **`group_react` 工具**交卷，不是文本 `[PASS]`：

- `pass: true` ⇒ 这一轮不发言（时间线看不到内容）；强制轮记 `forced_pass`。
- `pass: false` + 非空 `message` ⇒ 公开 `message`。
- `pass: false` + 空 `message` ⇒ 记 `empty` / `forced_empty`，不写公开行。
- 交卷纪律与内置成员一致：非法调用会收到一行错误结果（可修正后重试）；turn 结束还没交卷，会追加一个输入恰为「请以 group_react 收尾。」的提醒 turn，**没有次数上限**，也不会因此记失败。
- **群主合并轮**用 `group_route`（三字段 `{pass, message, members}`），不是 `group_react`；
  按轮类型校验：反应轮只收 `group_react`、群主轮只收 `group_route`，交错调用会收到一行
  `isError` 点名本轮该用哪个。详见上面「外部成员当群主」。

## 失败时看到什么

| 现象 | 原因 | 怎么办 |
|---|---|---|
| 发送/探测报错，正文点名「没有找到可用的 Codex CLI」并列出「试过的位置」 | 自动发现链全部落空（没装、没在 PATH、商店包/npm/版本管理器都没有） | 安装 Codex CLI 并登录；或在 **Codex provider 条目**的 `command` 写绝对路径 |
| 探测失败，提示「模型发现失败」并同时点名 `model/list` 与缓存文件 | Codex 未登录 / 网络不可用，且 `<当前数据根>/codex/models_cache.json` 不存在或读不了 | 在对应独立目录完成 Codex 登录；或手填模型名（模板仍可保存） |
| 发消息报「App Server 启动失败 / 握手失败」 | `command` 指向的不是可用的 codex，或该版本不支持 app-server 协议 | 跑 `codex --version` 确认；升级 Codex；在 provider 的 `command` 指向正确的可执行文件 |
| 报「登录失效 / 未登录」 | Codex 侧登录过期 | 在当前版本的独立目录重新登录 Codex |
| 报「非 git 工作区」相关错误 | Codex 的某些能力要求工作目录是 git 仓库 | 把会话/组的工作路径切到一个 git 仓库，或接受该能力不可用 |
| 下一轮突然从「首轮情境」重新开始 | Codex 的 native thread 丢了（被外部清理、进程异常退出等） | 这是既定恢复：会新建 thread + 重新发首轮情境（群名册/触发消息）。更早的 native 历史**不可恢复** |
| 某步 `failed`，错误里带 `turn "<id>" 失败：<原因>` | Codex 的 turn 失败（模型错误、被中断等） | 按原因修；失败 turn 不写公开行。注意：失败后下一轮**可能重复投递**同一批公开行（水位只在前一轮成功时推进） |
| 发图片时提示「图片未发送」 | v1 不转发图片附件给外部 harness | 用文字描述，或改用内置 HTTP provider 的模板 |
| 群成员视图显示一句外部说明，而不是「本次运行内没发过言」 | 这是外部成员的正常占位（它没有本产品快照） | 属正常行为，不是错误 |

## 已知限制（请先读）

- **兼容性**。群内运行器须返回只读且无网络的沙箱状态，MCP 目录只能包含 AliasAgent 服务。版本过旧、额外的 MCP 服务或配置不兼容时可能无法运行。请使用可信运行器。协议检查不能防范伪造能力的可执行文件。
- **v1 不转发图片附件**：粘贴图片会提示「图片未发送」。
- **turn 失败后下一轮可能重复投递**同一批公开行（见上表）。
- **thread 丢失后，更早的 native 历史不可恢复**：只能从新一轮 bootstrap 重新开始。
- **只保存模板不会热更新运行中的外部成员**：改模板 / 覆盖层会重建实例（并清空该成员的 thread 状态），下一次从新人格开始；正在跑的那一轮不会中途改变。
- **每个外部成员一个 Codex 进程**：内存 / 句柄成本随成员数增长。
- **MCP 令牌走本机 loopback（回环地址）**：本机其它进程若拿到令牌，理论上可以冒充该成员调用 `group_react` / `group_route` 或该成员被勾选的应用工具。这是本机信任边界内的设计，不对局域网开放。
- **Codex 版本 / 协议变化可能导致适配失败**：本产品按 app-server 的 JSON-RPC 协议对接，Codex 大版本改动可能让适配失效；失败会以可归因错误显示。
- **`model/list` 依赖登录与网络**：失败时回退 `<当前数据根>/codex/models_cache.json`；两者都失败只能手填模型。
- **不支持 Claude Code**（本版没有它的适配器）；Gemini CLI 后续再看。

## 相关文档

- [配置项](configuration.md)：`providers` 的 `kind` / `command` / 两个超时键的完整键表与 JSON 示例。
- [Provider 与模型目录](provider-models.md)：探测与目录回退的通用规则。
- [群聊](group-chat.md)：外部成员在群里的反应、mention、群主路由与成员视图。
- [Agent 模板](agent-templates.md)：模板编辑器里 Codex provider 的模型 / 档位下拉与条件字段。
- [web 管理屏](web-management.md)：Providers 页的 Codex 类型与模板页的 provider 驱动控件。
