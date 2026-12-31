# windows-release-directory Specification

## Purpose
规定 Windows x64 版本目录的内容、构建校验和升级行为，使用户能在仓库外启动应用，并在切换版本时保留日常数据。
## Requirements
### Requirement: Windows x64 版本目录可独立运行
构建入口 SHALL 从干净输出组装可搬移、可只读运行的带版本目录和文件清单。桌面壳、核心执行运行时、Web、sidecar 及必需的工具依赖 SHALL 只从该目录或明确声明的系统组件解析。运行端无需源码仓库、包缓存、开发 SDK 或构建工具，程序包 SHALL 排除用户配置、数据库、认证信息和测试工作区。缺失或损坏必需文件 SHALL 在启动时点名并说明如何恢复完整目录。

#### Scenario: 干净机器搬移与持久化
- **WHEN** 在仅满足文档所列系统前置的 Windows x64 环境，将版本目录复制到含空格和中文的只读路径，从其他目录启动
- **THEN** 壳连接自己启动的核心并加载 Web，受控模型完成对话、工作区中文文件被实际读写搜索，关闭重开后 SQLite 消息可查，程序目录无新增持久数据

#### Scenario: 缺件与可选能力
- **WHEN** 缺少清单中必需的原生库，或仅未安装可选的浏览器运行依赖、Codex CLI 或自配 MCP 服务
- **THEN** 前者可归因失败且不从仓库补件；后者能使用基础聊天与文件工具，在配置或调用受影响能力时给出具体原因

### Requirement: 发布、升级与开发构建互不覆盖
发布构建 SHALL 输出独立版本且在校验成功后才宣布可用。开发重编或一次失败的发布构建不得覆盖正在运行的版本。新版日常程序 SHALL 沿用日常数据；数据库变更须先安全备份，失败不得破坏原数据，旧版遇到不支持的数据版本须拒绝写入。

#### Scenario: 使用日常版时进行开发
- **WHEN** 日常聊天处于活动状态，开发者重新构建 DLL、重启开发版并并行运行文件测试
- **THEN** 日常版的进程、监听地址、加载的 DLL 和进行中的对话保持有效，其他环境的会话、配置和文件标记未出现于日常环境

#### Scenario: 切换版本与迁移失败
- **WHEN** 用户关闭旧版并从新目录启动新版，再用测试夹具触发一次迁移失败
- **THEN** 正常升级可读原会话及附件，失败分支保留可恢复的一致旧库，提示恢复位置，不以空库伪装成功

### Requirement: Windows 新发布目录包含经校验的 Rust 启动链
新 Windows x64 发布 SHALL 在清单中明确声明 Rust 传输及宿主文件，将宿主、原生 Rust worker 和 CLI 和现有运行依赖打入同一版本目录并核验。历史目录 SHALL 由各自完整版本处理。含有新版 Rust 宿主清单项但缺失传输声明的包 MUST NOT 被识别为旧版。发布壳 SHALL 保留默认 daily 和显式 dev、test。

#### Scenario: 完整目录可独立运行
- **WHEN** 在未安装旧 SDK 的 Windows x64 环境运行完整候选目录
- **THEN** 壳启动同包 Rust 宿主和原生 Rust worker，桌面 Web 与管理 CLI 能连接同一个核心，程序目录保持只读可用

#### Scenario: 旧布局和损坏新布局分别处理
- **WHEN** 校验旧清单，或者新清单的 Rust 声明缺件、越界、未知或哈希错误
- **THEN** 当前校验拒绝旧布局，损坏新布局在启动前报告具体原因，且不尝试启动替代核心

### Requirement: 前一版本可显式同根回退
候选 SHALL 维持前一版本的数据可读写性及数据锁互斥。运行过程 MUST NOT 自动改用前版或同时启动另一核心。

#### Scenario: 前版、候选和前版顺序打开同一隔离数据根
- **WHEN** 从前一版本保留的配置及会话启动候选，完成新会话和资源写入，再完全退出候选并以原版本重新打开
- **THEN** 两次切换均从同一数据根读回既有及新增历史与附件，前一版本仍可写入，任一时刻只有一个核心持有读写权

### Requirement: Windows 正式原生目录独立运行

Windows 原生发布目录 SHALL 独立提供 Rust 核心、业务实现和管理 CLI，保持发布壳、Web、原生工具和资源的完整性，不能从仓库或机器上的旧工具链补件。

#### Scenario: 在独立目录运行

- **WHEN** 从仓库外启动 Windows 原生目录并通过包内 CLI 执行实际操作
- **THEN** 程序及子进程不加载旧核心、快照或内核文件，进程树、监听、关停与错误取证可验证

#### Scenario: 需要的原生产物缺失

- **WHEN** 校验发现核心、CLI、原生依赖或资源缺件
- **THEN** 明确指出缺件或损坏项，拒绝使用不完整目录

### Requirement: 原生构建是唯一默认路径

标准发布脚本 SHALL 在无引擎选择参数时构建 Rust 宿主、Rust 业务进程和 Rust CLI，拒绝混入旧运行时或测试夹具。源码根、发布目录、用户数据和测试目录 MUST 保持隔离。

#### Scenario: 默认构建和回退
- **WHEN** 执行默认构建并检查完整性，随后需要回到历史版本
- **THEN** 构建无需旧 SDK，回退依赖历史完整包和兼容数据或备份，新壳不尝试运行旧内核

### Requirement: Windows 正式版同时交付管理 CLI

每个 Windows x64 正式版本目录 SHALL 包含根目录命令 `aliasagent.exe`，可在系统没有源码、包缓存、旧核心、旧界面框架、Node 或 .NET SDK 时运行。入口及其所需文件 SHALL 纳入版本清单、哈希校验和缺件诊断。CLI 的帮助 SHALL 可离线读取；默认连接 daily，允许显式指定环境并验证目标身份。

#### Scenario: 在移动后的发布目录运行 CLI
- **WHEN** 在满足桌面版系统前置条件的 Windows 上，将版本目录移至只读的中文带空格路径，从无关目录运行 CLI
- **THEN** 核心关闭时仍可查看结构化方法说明；启动 daily 后能从该入口读其模板，且程序目录的文件清单及哈希保持一致

#### Scenario: 同时运行 daily 与 dev
- **WHEN** 两个环境有不同标记，运行正式版 CLI 的默认调用和显式 dev 调用，并给 daily 指定 dev 的端口
- **THEN** 前两次分别读取对应环境；错配调用在任何业务写入前失败并指出目标

#### Scenario: 发布目录缺失或混入另一版 CLI
- **WHEN** 校验副本中移除 CLI 或替换为哈希不同的文件
- **THEN** 发布目录验证失败并点名文件；未改动的候选目录通过校验

### Requirement: 正式发布沿用实际验收的候选目录
发布流程 SHALL 对同一份带版本号的候选产物完成独立运行和真实群聊验收，记录清单文件及 CLI 的 SHA-256。本机发布安装时 SHALL 以经校验的候选目录为源，核对清单及 CLI 哈希后原地安装至固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\`，并保留上一版归档 ZIP 维持可回退性。更换或重新构建候选后 SHALL 对新产物重新验收。

#### Scenario: 验收后原样安装至固定目录
- **WHEN** 候选包已完成清单与 CLI 双哈希核验并执行 `scripts/install_windows_release.ps1`
- **THEN** `%LOCALAPPDATA%\Programs\AliasAgent\app\` 内清单及 CLI 哈希与验收记录一致，旧的带版本号安装目录被清理，仓库 `build\release-packages\` 保留当前版与上一版 ZIP 归档

#### Scenario: 交付内容与已验收的内容不同
- **WHEN** 候选副本中的文件被篡改或哈希与传入的预期清单/CLI 哈希不符
- **THEN** `scripts/install_windows_release.ps1` 在写入目标安装目录前即校验失败并中止，原安装目录保持不变

### Requirement: 新版发布目录中解码器的双向校验

Windows 发布构建、包检查器、桌面壳和自检 MUST 对同一版本的必需件、允许路径及校验方式达成一致，不得以删除功能组件通过检查。

#### Scenario: 完整的新版本目录

- **WHEN** 目录包含当前契约的 tools/ffmpeg.exe 且清单、路径和内容均正确
- **THEN** 离线校验与壳布局检查都接受这一组件，运行时解析到同一位置

#### Scenario: 缺件、移位与额外组件

- **WHEN** 移除解码器后重建清单、替换内容、放到其他位置或混入未知本机组件
- **THEN** 各检查入口均拒绝相应异常，指出具体文件和原因，保留对旧版本的原有支持边界

### Requirement: 发布目录标准化 ZIP 归档与双哈希校验清单

发布工具链 SHALL 提供独立归档脚本，仅在目标 Windows x64 发布目录通过逐文件清单校验后，才将其封装为保留顶层版本目录结构、条目路径统一使用正斜杠的 ZIP 归档、UTF-8 无 BOM 的 `.sha256` 文件与结构化哈希清单（至少记录版本号、目录名、`release-manifest.json` 小写 SHA-256、`aliasagent.exe` 小写 SHA-256、ZIP 小写 SHA-256 与文件数），且 MUST NOT 写入或修改源发布目录。支持往返解压并复用 `test_windows_release.ps1` 核对双哈希与逐文件清单。

#### Scenario: 已校验发布目录无损归档与往返复核

- **WHEN** 对一个通过 `test_windows_release.ps1` 的只读 Windows 发布目录运行归档脚本并启用往返校验
- **THEN** 输出目录 SHALL 生成 `AliasAgent-<version>-win-x64.zip`、UTF-8 无 BOM 的 `.sha256` 与 `-hashes.json`，源发布目录保持零改动；ZIP 条目路径均为正斜杠，解压后顶层目录名与版本一致、经 `test_windows_release.ps1` 核对逐文件清单及清单/CLI 双哈希全部吻合

#### Scenario: 损坏目录、目录包含冲突或未授权覆盖均被拒绝

- **WHEN** 对缺失/篡改文件的发布目录副本、将输出目录指向源发布目录内部、或在未传 `-Force` 时重复写入已存在归档路径运行归档脚本
- **THEN** 脚本 SHALL 以非零退出码拒绝打包并指出具体原因，且 SHALL NOT 留下残缺 ZIP 或破坏既有文件

### Requirement: 仅手动触发的 GitHub Releases 草稿发布工作流

仓库 SHALL 提供仅通过 `workflow_dispatch` 手动触发的 Windows Release GitHub Actions 工作流：严格校验 `version`（semver）及 `draft`/`prerelease`（布尔值）、全部用户输入经 `env:` 传递并禁止在 `run:` 内直接插值 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`、完整准备 `build_windows_release.ps1` 所需构建前置（含固定 SHA-256 校验的 `tools/rg.exe`、`VCPKG_ROOT` 与 `curl[schannel]`/`zlib`、`pwsh`、`global.json` .NET、Rust 与 Node）、依次执行标准发布构建、逐文件清单校验、同步等待的无窗口 `--selftest`、CLI 帮助校验与带往返复核的 ZIP 归档，并默认以草稿（`draft: true`）形式绑定目标提交 SHA 上传至 GitHub Releases。

#### Scenario: 工作流契约满足手动触发、草稿默认、完整前置与防注入边界

- **WHEN** 静态核查 `.github/workflows/windows-release.yml`
- **THEN** 工作流 SHALL 仅声明 `workflow_dispatch` 触发、默认 `draft: true`、配置 `pwsh` 与 `tools/rg.exe` / `VCPKG_ROOT` 准备步骤、禁止 `run:` 内直接插值 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`，并串联标准构建、同步等待的 `--selftest`、往返 ZIP 归档与 `gh release create`

### Requirement: Windows 本机正式版采用固定单目录原地安装与安全升级
Windows 本机正式版安装脚本 `scripts/install_windows_release.ps1` SHALL 将校验通过的发布包安装到固定目录 `%LOCALAPPDATA%\Programs\AliasAgent\app\`，通过 staging 校验与原子替换完成升级，并在替换成功后清理旧版本目录；仓库构建目录 `build\windows-release\` 与对外分发 ZIP 归档 SHALL 保持带版本号结构不变。

#### Scenario: 首次安装与原地升级清理旧版
- **WHEN** 对通过 `test_windows_release.ps1` 校验的新版本目录运行 `scripts/install_windows_release.ps1`
- **THEN** 脚本先备份日常 `aliasagent.db` 与 `config.json`、复制到 `app.staging` 完成包校验与独立数据根 `--selftest` 后原子替换为 `app\`，替换成功后删除 `app.old` 及 `%LOCALAPPDATA%\Programs\AliasAgent\` 下的旧 `AliasAgent-<version>-win-x64` 目录；开发版（`shell\dist`、端口 `16706`、`.aliasagent-dev`）不受任何影响

#### Scenario: 切换或校验失败时自动回滚
- **WHEN** `app.staging` 校验失败或目录重命名切换失败
- **THEN** 原 `app\` 目录保持完整可用（若已移为 `app.old` 则立即还原），不删除任何既有旧版目录或构建产物，并向调用方返回非零退出码与明确原因

#### Scenario: 快捷方式与用户 PATH 同步维护
- **WHEN** 安装成功并启用快捷方式及 `-UpdateUserPath` 维护
- **THEN** 正确更新中文/英文正式版快捷方式指向 `app\AliasAgent.Desktop.exe`（在 Windows PowerShell 5.1 下亦不产生中文文件名乱码）并删除重复的 `AliasAgent.Desktop.lnk`（不改动开发版快捷方式）；用户 `HKCU\Environment\Path` 移除旧 `AliasAgent-*` 条目并保留唯一一条 `%LOCALAPPDATA%\Programs\AliasAgent\app`，其余非 AliasAgent 条目原样不变

#### Scenario: 仓库构建产物与旧备份按保留策略清理
- **WHEN** 启用 `-PruneBuildOutputs` 或 `-PruneBackupsKeep <N>`
- **THEN** `build\windows-release\` 仅保留当前版目录，`build\release-packages\` 保留当前版与上一版完整 ZIP 套件供回退，`backups\` 仅清理超出最近 `N` 份的 `pre-*` 目录且保留 `v15-*`、`v20-*` 等非 `pre-*` 备份

