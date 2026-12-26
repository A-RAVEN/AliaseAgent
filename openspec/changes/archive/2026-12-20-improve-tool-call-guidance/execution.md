# 工具调用条件与反馈核对

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

| 工具 | 处理依据 |
| --- | --- |
| read_file、list_dir、get_current_time、glob_file、grep_file | 默认免认领，群可收窄。搜索目录用 root，模式错误保留 error 并给出 hint。修正非 ASCII 模式错误截断一个 UTF-8 字节导致的非法 JSON。 |
| write_file、edit_file、read_image | 需要工作授权。覆盖与先读再编辑语义不同，重复匹配默认拒绝，修正 replace_all 的参数描述。 |
| run_command、job_list、job_output、job_kill、read_spill | 需要当前任务，保留作业与引用作用域。修正命令权限范围、非零退出和后台交付时点。 |
| read_video、video_overview、read_video_frames、generate_image | 保留通道能力、媒体预算和引用检查，视频参数另由视频变更更新。 |
| group_create_child、group_external_send、group_external_read、group_external_decide | 需任务且另有群关系授权，保留收件人和请求幂等参数。 |
| mcp_register、mcp_unregister、mcp_list、动态 MCP | 管理操作按群策略。动态项按绑定检查，外部说明不决定豁免。 |
| prompt_lookup、prompt_draft、load_skill、spawn_subagent、read_context_source | 保留场景、技能文件、委派和上下文可见性条件。全局追加不等同于免认领。 |
| browser_navigate、browser_click、browser_type、browser_snapshot、web_search、web_fetch | 保留启动发现的可用工具与动态服务清单，需授权。 |
| group_work、group_react、group_route、group_read、group_send | 各自按发言、工作管理与角色规则执行，避免要求先领任务才能认领。 |

`build/guide-policy.log` 的目录键、必填参数、群覆盖、同名换绑定、外部桥 tools/list 和未授权拒绝相关 4 项通过。`build/guide-search.log` 本地 rg 搜索 32 项通过，rg 存在时没有运行缺失分支。`build/guide-bridge.log` 中群提示通过，外部桥错误指引已到达，纠正后因 Cargo 测试目录未提供 tools/rg.exe 失败。按 runtime_paths.h 的程序根契约传入包含工具的仓库根 `ALIASAGENT_PROGRAM_ROOT`，`build/guide-bridge-root.log` 验证同一 DLL 和桥实际查到 a.txt。无上游模型或外部账号参与，不能推断模型试错率。

独立复审 guide_post 核对权限和实际准入、外部桥参数约束、DLL 原始记录后未发现阻断项。MCP 用模拟绑定，未测远端服务。

## 2026-12-20 归档核对

复用第五批开发版原始记录，未再次发送请求。证据目录为 `build/ux-dispatch-9b949fc/batch5/`。`final-host.json`、`artifacts-before.json`、`artifacts-after.json` 和 `sidecar-now.json` 对应仓库 `shell/dist/AliasAgent.Desktop.exe` 进程 48524、核心 38764 和 `%USERPROFILE%/.aliasagent-dev`，制品指纹前后一致。以下为两次独立的真实操作。

- 「交互修复 · 开发协作 · 9b949fc」的 `ux-9b949fc-5`，第 924 条。协调在发布前的 925 至 929 成功读取、列目录和搜索。成员在 934、938 分别认领后才写入。见 `sent.json`、`task5.json`、`tools.json`、`协调-usage.json` 和 `five-default.png`。本次只核对工具准入，保留原记录中的公开发言冗余。
- 「日常设置验收 · 同名子群」的 `ux-9b949fc-5-hash`，第 976 条。DeepSeek Flash 成员 general2 在 978 未获执行授权，私有错误保留 `execution_permission_required`，明确说明未执行及单独认领的方法。983 发布、985 认领后，988 同一命令成功，989 提交，994 确认。默认界面只有 998 一条答复，950115 字节和完整 SHA-256 与前后文件记录一致。见 `h5-send.json`、`hash-task.json`、`hash-tools.json`、`hash-usage.json`、`hash-answer.json`、`hash-answer.png`、`ref.json` 和 `ref-after.json`。

第五批的独立后审 final_five 已复核这次授权与实窗。上述记录证明了实际准入和纠正后的结果。目录声明、外部桥和搜索参数纠正分别按前述组件及本地工具记录核对，未据此推断模型依赖某句提示、试错率下降或远端 MCP 通过。
