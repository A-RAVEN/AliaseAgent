# windows-release-directory

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-db9d7651fd36f96c.a4207a18c8e2c0d5 干净机器搬移与持久化

**Windows x64 版本目录可独立运行** · 主规格

- **WHEN** 在仅满足文档所列系统前置的 Windows x64 环境，将版本目录复制到含空格和中文的只读路径，从其他目录启动
- **THEN** 壳连接自己启动的核心并加载 Web，受控模型完成对话、工作区中文文件被实际读写搜索，关闭重开后 SQLite 消息可查，程序目录无新增持久数据

### S-26959306eb53535a.7db7a271db8a2c3e 缺件与可选能力

**Windows x64 版本目录可独立运行** · 主规格

- **WHEN** 缺少清单中必需的原生库，或仅未安装可选的浏览器运行依赖、Codex CLI 或自配 MCP 服务
- **THEN** 前者可归因失败且不从仓库补件；后者能使用基础聊天与文件工具，在配置或调用受影响能力时给出具体原因

### S-673f6c48eeb0b73a.11b2158f9ec33964 使用日常版时进行开发

**发布、升级与开发构建互不覆盖** · 主规格

- **WHEN** 日常聊天处于活动状态，开发者重新构建 DLL、重启开发版并并行运行文件测试
- **THEN** 日常版的进程、监听地址、加载的 DLL 和进行中的对话保持有效，其他环境的会话、配置和文件标记未出现于日常环境

### S-514d57ecc21516df.010acefc0090fe2e 切换版本与迁移失败

**发布、升级与开发构建互不覆盖** · 主规格

- **WHEN** 用户关闭旧版并从新目录启动新版，再用测试夹具触发一次迁移失败
- **THEN** 正常升级可读原会话及附件，失败分支保留可恢复的一致旧库，提示恢复位置，不以空库伪装成功

### S-8a76c997fc0e553d.e442f70ada2fb6d5 完整目录可独立运行

**Windows 新发布目录包含经校验的 Rust 启动链** · 主规格

- **WHEN** 在未安装旧 SDK 的 Windows x64 环境运行完整候选目录
- **THEN** 壳启动同包 Rust 宿主和原生 Rust worker，桌面 Web 与管理 CLI 能连接同一个核心，程序目录保持只读可用

### S-f93b4d917f85b166.193af4f152e61ea5 旧布局和损坏新布局分别处理

**Windows 新发布目录包含经校验的 Rust 启动链** · 主规格

- **WHEN** 校验旧清单，或者新清单的 Rust 声明缺件、越界、未知或哈希错误
- **THEN** 当前校验拒绝旧布局，损坏新布局在启动前报告具体原因，且不尝试启动替代核心

### S-0bf3da97b0dee076.421c8d795601801a 前版、候选和前版顺序打开同一隔离数据根

**前一版本可显式同根回退** · 主规格

- **WHEN** 从前一版本保留的配置及会话启动候选，完成新会话和资源写入，再完全退出候选并以原版本重新打开
- **THEN** 两次切换均从同一数据根读回既有及新增历史与附件，前一版本仍可写入，任一时刻只有一个核心持有读写权

### S-f9b6a664e29a6798.afa67c6059076d65 在独立目录运行

**Windows 正式原生目录独立运行** · 主规格

- **WHEN** 从仓库外启动 Windows 原生目录并通过包内 CLI 执行实际操作
- **THEN** 程序及子进程不加载旧核心、快照或内核文件，进程树、监听、关停与错误取证可验证

### S-efefcf9887d6a528.f5fabb1a9578c5d9 需要的原生产物缺失

**Windows 正式原生目录独立运行** · 主规格

- **WHEN** 校验发现核心、CLI、原生依赖或资源缺件
- **THEN** 明确指出缺件或损坏项，拒绝使用不完整目录

### S-d4eef7999901ebfb.05e72ce9b6db0fc2 默认构建和回退

**原生构建是唯一默认路径** · 主规格

- **WHEN** 执行默认构建并检查完整性，随后需要回到历史版本
- **THEN** 构建无需旧 SDK，回退依赖历史完整包和兼容数据或备份，新壳不尝试运行旧内核

### S-8134650eab6ea197.adf9ca92ba574321 在移动后的发布目录运行 CLI

**Windows 正式版同时交付管理 CLI** · 主规格

- **WHEN** 在满足桌面版系统前置条件的 Windows 上，将版本目录移至只读的中文带空格路径，从无关目录运行 CLI
- **THEN** 核心关闭时仍可查看结构化方法说明；启动 daily 后能从该入口读其模板，且程序目录的文件清单及哈希保持一致

### S-7611594ae6e4cca9.8a7a093108b626f2 同时运行 daily 与 dev

**Windows 正式版同时交付管理 CLI** · 主规格

- **WHEN** 两个环境有不同标记，运行正式版 CLI 的默认调用和显式 dev 调用，并给 daily 指定 dev 的端口
- **THEN** 前两次分别读取对应环境；错配调用在任何业务写入前失败并指出目标

### S-40b7c44ea29015ba.9338feb30480ad01 发布目录缺失或混入另一版 CLI

**Windows 正式版同时交付管理 CLI** · 主规格

- **WHEN** 校验副本中移除 CLI 或替换为哈希不同的文件
- **THEN** 发布目录验证失败并点名文件；未改动的候选目录通过校验

### S-a96bb0094e987fde.e91a6a831ffb5c4a 验收后原样交付

**正式发布沿用实际验收的候选目录** · 主规格

- **WHEN** 候选包已在仓库外完成 CLI、同版核心和真实群任务验收，将它复制或移动到新的正式版本目录
- **THEN** 正式目录的清单及 CLI 哈希与验收记录一致，清单内逐文件校验通过，既有版本目录保留；发布记录关联同一候选的证据

### S-9bd76b0ee11ed249.a7a69296f168ffc9 交付内容与已验收的内容不同

**正式发布沿用实际验收的候选目录** · 主规格

- **WHEN** 在测试副本中替换 CLI 并同步更新内部清单，或修改清单中的其他文件
- **THEN** 对照目录外保存的验收哈希、再按清单校验，能发现差异并阻止将该副本标记为已验收版本

### S-9bd76b0ee11ed249.d502ae1ac80c48d7 交付内容与已验收的内容不同

**正式发布沿用实际验收的候选目录** · standardize-windows-in-place-release-install (MODIFIED)

- **WHEN** 候选副本中的文件被篡改或哈希与传入的预期清单/CLI 哈希不符
- **THEN** `scripts/install_windows_release.ps1` 在写入目标安装目录前即校验失败并中止，原安装目录保持不变

### S-9cffaf12566e31ad.f880823c7672b6ca 完整的新版本目录

**新版发布目录中解码器的双向校验** · 主规格

- **WHEN** 目录包含当前契约的 tools/ffmpeg.exe 且清单、路径和内容均正确
- **THEN** 离线校验与壳布局检查都接受这一组件，运行时解析到同一位置

### S-bfde67b611d92fa2.774d57a885b0c82b 缺件、移位与额外组件

**新版发布目录中解码器的双向校验** · 主规格

- **WHEN** 移除解码器后重建清单、替换内容、放到其他位置或混入未知本机组件
- **THEN** 各检查入口均拒绝相应异常，指出具体文件和原因，保留对旧版本的原有支持边界

### S-2971657e333f451f.c9b9cf5842a44e36 已校验发布目录无损归档与往返复核

**发布目录标准化 ZIP 归档与双哈希校验清单** · 主规格

- **WHEN** 对一个通过 `test_windows_release.ps1` 的只读 Windows 发布目录运行归档脚本并启用往返校验
- **THEN** 输出目录 SHALL 生成 `AliasAgent-<version>-win-x64.zip`、UTF-8 无 BOM 的 `.sha256` 与 `-hashes.json`，源发布目录保持零改动；ZIP 条目路径均为正斜杠，解压后顶层目录名与版本一致、经 `test_windows_release.ps1` 核对逐文件清单及清单/CLI 双哈希全部吻合

### S-9da597b9860efcd6.287b0f1731c726ee 损坏目录、目录包含冲突或未授权覆盖均被拒绝

**发布目录标准化 ZIP 归档与双哈希校验清单** · 主规格

- **WHEN** 对缺失/篡改文件的发布目录副本、将输出目录指向源发布目录内部、或在未传 `-Force` 时重复写入已存在归档路径运行归档脚本
- **THEN** 脚本 SHALL 以非零退出码拒绝打包并指出具体原因，且 SHALL NOT 留下残缺 ZIP 或破坏既有文件

### S-5fb99541baf31209.7cc56c3f5f8028ba 工作流契约满足手动触发、草稿默认、完整前置与防注入边界

**仅手动触发的 GitHub Releases 草稿发布工作流** · 主规格

- **WHEN** 静态核查 `.github/workflows/windows-release.yml`
- **THEN** 工作流 SHALL 仅声明 `workflow_dispatch` 触发、默认 `draft: true`、配置 `pwsh` 与 `tools/rg.exe` / `VCPKG_ROOT` 准备步骤、禁止 `run:` 内直接插值 `${{ github.event.inputs.* }}` 或 `${{ inputs.* }}`，并串联标准构建、同步等待的 `--selftest`、往返 ZIP 归档与 `gh release create`

### S-207fe6dff1b90641.f7a09a89a950fb7e 首次安装与原地升级清理旧版

**Windows 本机正式版采用固定单目录原地安装与安全升级** · standardize-windows-in-place-release-install (ADDED)

- **WHEN** 对通过 `test_windows_release.ps1` 校验的新版本目录运行 `scripts/install_windows_release.ps1`
- **THEN** 脚本先备份日常 `aliasagent.db` 与 `config.json`、复制到 `app.staging` 完成包校验与独立数据根 `--selftest` 后原子替换为 `app\`，替换成功后删除 `app.old` 及 `%LOCALAPPDATA%\Programs\AliasAgent\` 下的旧 `AliasAgent-<version>-win-x64` 目录；开发版（`shell\dist`、端口 `16706`、`.aliasagent-dev`）不受任何影响

### S-efdfd66d1e7c026f.ccbe1c84324a7fb9 切换或校验失败时自动回滚

**Windows 本机正式版采用固定单目录原地安装与安全升级** · standardize-windows-in-place-release-install (ADDED)

- **WHEN** `app.staging` 校验失败或目录重命名切换失败
- **THEN** 原 `app\` 目录保持完整可用（若已移为 `app.old` 则立即还原），不删除任何既有旧版目录或构建产物，并向调用方返回非零退出码与明确原因

### S-0dd81d08aa98e449.8f2f0f642f60bacc 快捷方式与用户 PATH 同步维护

**Windows 本机正式版采用固定单目录原地安装与安全升级** · standardize-windows-in-place-release-install (ADDED)

- **WHEN** 安装成功并启用快捷方式及 `-UpdateUserPath` 维护
- **THEN** 通过 `IShellLinkW` 正确更新中文/英文正式版快捷方式指向 `app\AliasAgent.Desktop.exe` 并删除重复的 `AliasAgent.Desktop.lnk`（不改动开发版快捷方式）；用户 `HKCU\Environment\Path` 移除旧 `AliasAgent-*` 条目并保留唯一一条 `%LOCALAPPDATA%\Programs\AliasAgent\app`，其余非 AliasAgent 条目原样不变

### S-b53dcc032b5beb9c.d040e32198edd7fe 仓库构建产物与旧备份按保留策略清理

**Windows 本机正式版采用固定单目录原地安装与安全升级** · standardize-windows-in-place-release-install (ADDED)

- **WHEN** 启用 `-PruneBuildOutputs` 或 `-PruneBackupsKeep <N>`
- **THEN** `build\windows-release\` 仅保留当前版目录，`build\release-packages\` 保留当前版与上一版完整 ZIP 套件供回退，`backups\` 仅清理超出最近 `N` 份的 `pre-*` 目录且保留 `v15-*`、`v20-*` 等非 `pre-*` 备份

### S-20104a20d84e8eaa.4e2060ad6881818f 验收后原样安装至固定目录

**正式发布沿用实际验收的候选目录** · standardize-windows-in-place-release-install (MODIFIED)

- **WHEN** 候选包已完成清单与 CLI 双哈希核验并执行 `scripts/install_windows_release.ps1`
- **THEN** `%LOCALAPPDATA%\Programs\AliasAgent\app\` 内清单及 CLI 哈希与验收记录一致，旧的带版本号安装目录被清理，仓库 `build\release-packages\` 保留当前版与上一版 ZIP 归档
