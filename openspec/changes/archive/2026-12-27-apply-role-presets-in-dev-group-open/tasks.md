## 1. CLI 与 MCP 角色预设解析与原子组装（Implementation）

- [x] 1.1 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 中为 `MemberSpec` 增加可选 `role_preset: Option<String>`，将 `parse_member_spec` 升级为向后兼容的 `<名称>:<模板>[:<角色预设>]` 解析（拒绝 `<2` 段、`>3` 段或空段，返回退出码 `2` 的清晰错误），并同步更新 `parse_open_args` 缺少 `--owner` 时的格式提示。
- [x] 1.2 在 `rust/core-host/src/bin/aliasagent/dev_group.rs` 中实现纯函数预设解析器（`resolve_preset_overrides`），基于 `template.list` 响应校验 `rolePresets` 与 `templates`：未知预设或缺失模板在调用 `group.create` 前直接返回 `Error::Input`（未知预设列出可用预设名），并校验命中预设和模板的 `tools` 字段均为数组（缺失或非数组时报错而不静默返回空数组）；计算 `toolsSubset = preset.tools ∩ template.tools`（保序去重、只收紧不越权）与 `omittedTools`，并组装 `overrides: { toolsSubset, systemPromptAppend }` 嵌入 `build_create_params`。
- [x] 1.3 更新 `run_open`：仅在至少一位成员指定了 `role_preset` 时先调用一次 `template.list`（零预设调用不增加额外 RPC），将解析后的覆盖原子随 `group.create` 提交，并在返回 JSON 中附带 `appliedPresets`（仅含指定预设的成员，按 `owner` 后 `members` 顺序，每项含 `name`、`templateName`、`rolePreset`、`toolsSubset`、`omittedTools`）。
- [x] 1.4 在 `rust/core-host/src/bin/aliasagent/mcp_server.rs` 中扩展 `aliasagent_dev_group_open` 的描述及 `owner` / `members.items` schema 增加可选 `rolePreset` 字符串（说明 `dev-owner`、`dev-coder`、`dev-reviewer`），在 `parse_member_obj` 中解析并校验（非字符串或空白返回输入错误），确保 `--participant-only` 仍严格仅列出 6 个受限 `aliasagent_participant_*` 工具。
- [x] 1.5 更新 `rust/core-host/src/bin/aliasagent/usage.txt` 与 `Docs/user-guide/external-dev-workflow.md`，补充 `<名称>:<模板>[:<角色预设>]`、`rolePreset` 与 `appliedPresets` 的离线用法与示例。

## 2. 单元与契约回归测试（Unit & Contract Regression）

- [x] 2.1 在 `dev_group.rs` 单元测试中覆盖：2 段兼容解析、3 段预设解析、空段/超段报错、未知预设名拦截（错误列出可用预设）、缺失模板拦截、模板工具全交集与部分交集（`omittedTools` 非空且不越权）、以及未指定预设时生成的 `group.create` 参数不含多余 `overrides`。
- [x] 2.2 在 `mcp_server.rs` 单元测试中覆盖：`aliasagent_dev_group_open` schema 含 `rolePreset`、`parse_member_obj` 接受合法/缺省 `rolePreset` 并拒绝空白或非字符串、`--participant-only` 严格维持 6 个工具。
- [x] 2.3 运行 `cargo test --bin aliasagent` 及全量 Rust 6-crate workspace 测试（0 警告全绿），并运行 `openspec validate --strict`、`python scripts/sync_regression_cases.py` 与 `python scripts/sync_regression_cases.py --check` 确认回归手册同步无误。

## 3. 唯一开发版真实用户路径验收（Real Dev-Instance GUI/CLI Acceptance）

- [x] 3.1 原地构建开发版配套 `aliasagent.exe`，连接唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + `%USERPROFILE%/.aliasagent-dev`，严禁使用副本或临时数据根，严禁删除任何测试群），先验证负例：传入不存在的预设（如 `general:not-a-preset`）返回退出码 `2`、列出可用预设且不新建群。
- [x] 3.2 在唯一开发版执行真实正例：通过 `aliasagent --profile dev dev-group open`（带 `--owner 群主:general:dev-owner --member 编码员:general:dev-coder --member 审查员:general:dev-reviewer`，复用 `caller.list` 中已有调用者或省略 `--caller-id`，不额外重复登记调用者），核对 stdout 的 `appliedPresets`、再以 `group.list` 按新建 `groupId` 读回三名成员持久化的 `overrides` 与 `effective.tools` / `effective.systemPrompt`（确认 `dev-reviewer` 与 `dev-owner` 不含 `write_file`/`edit_file`，`dev-coder` 含完整编码工具），并验证一次本机 stdio `aliasagent --profile dev mcp-server` 的 `tools/list` 含 `rolePreset` 字段。
- [x] 3.3 在唯一开发版可见窗口中通过 `workspace.show`（实测参数键为 `{"target":"groupComposer","id":"..."}`）与 `workspace.inspect` 定位该新建群并取得非交互只读截图（核实群成员列表与零异常弹窗 `ALERTS=0`），在验收记录中写明群 ID、成员 ID、工具子集核对结论及截图路径，保留全部真实聊天与记录不动。

## 4. 独立复审与归档准备（Independent Post-Review & Closeout）

- [x] 4.1 派发未参与实施的独立子 agent 对照原始需求、源码 diff、单测输出与唯一开发版实测证据逐项复审，修复所有阻断项并获复核通过后再归档并同步 `Docs/RoadMap.md`、`TODO.md` 与 `Docs/Regression/README.md`。
