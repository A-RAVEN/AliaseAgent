## ADDED Requirements

### Requirement: `dev-group` 与完整模式 MCP 支持显式 `--auto-start-background` 后台拉起

管理 CLI 的 `dev-group` 子命令（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary`）SHALL 支持显式可选标志 `--auto-start-background`（默认关闭），完整模式 stdio `mcp-server` 的 6 个 `aliasagent_dev_group_*` 工具 SHALL 支持对应可选布尔字段 `autoStartBackground`（默认 `false`；`--participant-only` 严守 6 个受限工具且不提供任何拉起能力）：

1. **默认静默不变**：未显式指定 `--auto-start-background`（或 `autoStartBackground: true`）时，CLI/MCP MUST NOT 启动任何桌面壳或核心进程。
2. **仅在端点不可达时同源后台拉起**：显式开启后，仅当首次连接目标端点不可达时，CLI SHALL 按当前 `profile`（仅允许 `daily` 与 `dev`，`test` 返回输入错误退出码 `2`）定位严格同源的 `AliasAgent.Desktop.exe`（发布布局为同目录且存在 `release-manifest.json`，开发布局为同仓 `shell/dist/AliasAgent.Desktop.exe`），以独立分离进程启动 `--profile <profile> --background`（若 CLI 显式指定 `--port`/`--config` 则透传），等待 `core.ping` 就绪并通过 `profile`/数据根/协议身份核验后继续原操作；CLI 结束后后台桌面壳继续常驻托盘。
3. **冲突即止不误拉**：若目标端口已有进程响应但身份或数据根不匹配，CLI MUST 立即返回连接/身份错误（退出码 `3`），MUST NOT 拉起第二个实例或终止已有进程。

#### Scenario: 未运行开发版时通过 `--auto-start-background` 静默后台拉起并完成建群

- **WHEN** 开发版端口 `16706` 未监听，外部编程 Agent 运行 `aliasagent --profile dev dev-group open --auto-start-background ...`
- **THEN** CLI 定位同仓 `shell/dist/AliasAgent.Desktop.exe` 并以 `--profile dev --background` 分离拉起，等待 `core.ping` 核验通过后完成建群与授权返回合法 JSON，且屏幕不弹出可见主窗口、CLI 退出后开发版继续在托盘常驻

#### Scenario: 未传 `--auto-start-background` 或端口身份冲突时不拉起进程

- **WHEN** 目标端口未监听且未传 `--auto-start-background`，或目标端口已被不匹配的实例占用且传了 `--auto-start-background`
- **THEN** CLI 均直接返回连接/身份错误（退出码 `3`），不启动任何新进程也不干扰既有进程

#### Scenario: `--profile test` 与 `--participant-only` 受限边界

- **WHEN** 调用方对 `--profile test` 传入 `--auto-start-background`，或在 `mcp-server --participant-only` 下查询工具清单
- **THEN** `--profile test` 以输入错误（退出码 `2`）拒绝；`--participant-only` 仍仅暴露 6 个受限 participant 工具且不含后台拉起参数
