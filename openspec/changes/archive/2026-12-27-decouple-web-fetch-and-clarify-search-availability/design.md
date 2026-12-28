## Context

1. `rust/core-host/src/native/tools/catalog.rs` 的 `build(browser, providers)` 在 `names.is_empty()` 分支中同时调用了 `remove("web_search")` 与 `remove("web_fetch")`。核实全仓（Rust `tools.rs`/`catalog.rs`/`model.rs`/`templates.rs`/`video_tools.rs`、C++ sidecar、Web UI），此处是**唯一**把 `web_fetch` 耦合到搜索可用性的生产门控；`web_fetch` 实际只依赖目标 URL 与 SSRF 校验，不调用任何 `ISearchProvider` 或搜索密钥。
2. `templates.rs::listed()` 直接透传 `video_tools::resolve(cfg, t)` 的 `toolStates`，且 `rust/core-host/src/native/chat/model/media/tests.rs` 的 `video_template_inheritance` 强断言 `member_info["toolStates"] == row["toolStates"]`。因此只读 `toolStates["web_search"]` 必须落在共享的 `video_tools::resolve` 中，不能只在 `templates.rs` 单侧拼接。
3. `sidecar/src/search_provider.cpp` 的 `dispatch_web_search` 在 `all_providers.empty()` 时仅返回 `"No search providers configured"`，在 `selected.empty()` 时仅返回 `"None of the requested providers are configured"`；用户或诊断者在日志/卡片里看不到支持哪些后端或当前哪些后端可用。

## Goals / Non-Goals

- **Goals**：
  - 无任何搜索后端配置（甚至 `ensure_search_infra` 失败）时，`web_fetch` 依然保留在动态目录（含 `BASE` 与 `discover`）中并可按模板勾选与工作授权正常使用；
  - `web_search` 严格维持“无可用后端时不暴露给模型”的约束；
  - 在共享 `video_tools::resolve` 输出的只读 `toolStates.web_search` 与侧车 `dispatch_web_search` 的报错文案中提供清晰、脱敏、可执行的后端配置说明；
  - 同步更新 `Docs/user-guide/tools-web.md` 与 `Docs/user-guide/troubleshooting.md`，保证用户文档与产品行为一致。
- **Non-Goals**：
  - 不新增任何搜索服务商或免费抓取式搜索引擎；
  - 不修改 `web_fetch` 的 SSRF 黑名单、超时、体积限制或 Python/curl 抓取逻辑；
  - 不新增 UI 表单、设置页按钮或交互弹窗。

## Decisions

1. **工具目录解耦（`catalog.rs::build`）**：
   - 仅当 `names.is_empty()` 时移除 `web_search`，不再移除 `web_fetch`。
   - `BASE`（冷启动默认目录）同样保留 `web_fetch`、隐藏 `web_search`（搜索可用性仍待 `discover` 探测完成后生效）。
   - `catalog::discover` 中若 `ensure_search_infra` 失败，仅意味着搜索后端清单为空（隐藏 `web_search`），不得连带屏蔽 `web_fetch`。
2. **共享只读 `toolStates.web_search` 诊断（`video_tools.rs::resolve`）**：
   - 在 `rust/core-host/src/native/store/video_tools.rs` 抽取纯函数 `web_search_state(template_tools, search_available: bool) -> Value`，由 `resolve()` 调用 `tools::catalog::available("web_search")` 注入只读 `toolStates["web_search"]`（同时供 `template.list` 与 `member_info` 共享，保证 `assert_eq!(info["toolStates"], row["toolStates"])` 恒成立）。
   - 完整 5 字段契约（对齐 `web/src/protocol.ts`）：
     - `search_available == false`：`{"available": false, "defaultEnabled": false, "enabled": false, "source": "default", "reason": "未配置可用搜索后端（支持 deepseek、zhipuai、kimi）"}`；
     - `search_available == true` 且模板 `tools` 含 `"web_search"`：`{"available": true, "defaultEnabled": false, "enabled": true, "source": "explicit", "reason": "已启用"}`；
     - `search_available == true` 且模板 `tools` 不含 `"web_search"`：`{"available": true, "defaultEnabled": false, "enabled": false, "source": "default", "reason": "模板未启用"}`。
   - **严守边界**：不把 `web_search` 加入 `NAMES`/`AUDIO`/`CROSS`、`toolOverrides` 校验白名单或 `resolved["tools"]`，不影响已保存的 `tools` 保留逻辑，也不影响 Web `TemplatesPage` 对 `videoChoices`/`audioChoices`/`crossChoices` 的读取。
3. **侧车错误文案兼容增强（`search_provider.cpp::dispatch_web_search`）**：
   - `all_providers.empty()` 返回保留前缀 `"No search providers configured"`，追加 `": configure search.deepseek, search.zhipuai, or search.kimi in config.json"`。
   - `selected.empty()` 返回保留前缀 `"None of the requested providers are configured"`，追加 `"; available: <comma-separated names>"`，仅输出后端名，严禁输出任何密钥或 URL。
4. **测试与文档同步**：
   - 同步更新 `rust/core-host/src/native/tools/catalog/tests.rs` 与 `rust/core-host/src/native/store/tests.rs`（`rc5_conditional_tool_catalog_agrees_across_cli_validation_and_model_definitions`）：断言 `BASE` 下 `"browser"` 缺席、`"web"` 组仅含 `"web_fetch"` 不含 `"web_search"`、`template.save` 接受 `"web_fetch"` 而继续以 `-32602` 拒绝 `"web_search"`；并新增针对纯函数 `web_search_state`（覆盖 `search_available = false / true` + 模板勾选/未勾选）与 `template.list` / `member_info` 一致性的单测。
   - 在 `sidecar/test/search_provider_test.cpp` 新增 Catch2 断言，验证无后端/不匹配后端的报错前缀、可用后端提示及配置密钥零回显。
   - 同步更新 `Docs/user-guide/tools-web.md` 与 `Docs/user-guide/troubleshooting.md`。

## Risks / Trade-offs

- **既有断言需按新契约更新**：`catalog/tests.rs`（`rc5_tool_discovery_fails_closed_per_feature_and_never_probes_a_chat_context`）与 `store/tests.rs`（`rc5_conditional_tool_catalog_agrees_across_cli_validation_and_model_definitions`）原本将 `web_fetch` 归入“无搜索配置时隐藏/拒绝”，本变更显式更新这两处断言以验证 `web_fetch` 独立可用而 `web_search` 继续隐藏/拒绝，同时不放宽 `browser_*`、`group_*`、`mcp__*` 边界。
- **SSRF 边界回归风险**：`web_fetch` 在无搜索配置场景下默认可被模板选用，实测须分别验证公开只读 HTTPS 正例与回环地址（`http://127.0.0.1/`）SSRF 拦截负例。

## Acceptance & User Path

- **用户看到什么**：在未配置任何搜索 API Key 的情况下，用户在 `template.list` / CLI 中看到 `toolStates.web_search` 明确标注未配置原因、`web_fetch` 可直接勾选；在群对话中贴入公开网页链接时模型可直接调用 `web_fetch` 抓取正文并答复，访问内网回环地址仍被 SSRF 拦截。
- **唯一开发版真实验收路径**：
  1. 在未配置搜索后端的 `%USERPROFILE%/.aliasagent-dev` 下通过官方 CLI 调 `template.list`，验证 `toolStates.web_search` 为 `available: false` 且含三家后端提示，且 `toolGroups` 含 `web_fetch`、不含 `web_search`；
  2. 经官方 CLI `template.derive` / `template.save` 新建隔离测试模板（不改动 `general`），显式勾选 `web_fetch`（网关模型 `magpie` / `deepseek/deepseek-flash`），新建独立单人群；
  3. 正例：发送公开只读 HTTPS 网址（如 `https://example.com/`），经 `group.view` + `message.query(privateMemberId)` 核实上传目录含 `web_fetch`、不含 `web_search`，模型实调 `web_fetch` 成功返回真实网页内容并公开答复；
  4. 负例：要求访问 `http://127.0.0.1/`，核实 `web_fetch` 被既有 SSRF 规则拒绝（`Fetch failed: internal address not allowed`）；
  5. 留存同窗只读 GUI 截图，全程 `ALERTS=0`，保留原群不删。
- **失败判据**：无搜索配置时 `web_fetch` 仍被隐藏、`web_search` 错误暴露给模型、`member_info` 与 `template.list` 的 `toolStates` 不一致、`dispatch_web_search` 暴露任何密钥或破坏原有前缀、或 SSRF 拦截失效，均判整体失败。
