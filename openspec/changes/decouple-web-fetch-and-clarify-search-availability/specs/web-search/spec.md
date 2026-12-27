## ADDED Requirements

### Requirement: 无可用搜索后端时的只读诊断与可执行错误说明

系统 SHALL 在保持「无可用搜索后端时不对模型暴露 `web_search` 工具」的前提下，通过只读模板工具状态与侧车调用返回向用户和调用方提供清晰的不可用原因，且 MUST NOT 暴露任何密钥或凭据。

#### Scenario: 模板列表反映搜索后端未配置原因

- **WHEN** `config.json` 未配置任何可用搜索后端（`deepseek`、`zhipuai`、`kimi` 均不可用），客户端经 `template.list` 读取模板状态
- **THEN** 返回的 `toolStates.web_search` SHALL 标明 `available: false`、`enabled: false` 与包含可配后端名（`deepseek`、`zhipuai`、`kimi`）的可读中文说明，且模型请求的工具清单中 SHALL NOT 出现 `web_search`

#### Scenario: 直接调用侧车搜索时的可执行错误指引

- **WHEN** 侧车 `dispatch_web_search` 在无可用后端时被调用，或请求的 `providers` 均不在已配置清单中
- **THEN** 返回 SHALL 保持 `ok: false` 与原有错误前缀（`No search providers configured` / `None of the requested providers are configured`），并附带可配后端列表或当前可用后端名，SHALL NOT 包含任何密钥或凭据值
