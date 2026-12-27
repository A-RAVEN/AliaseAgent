## Context

1. `rust/core-host/src/native/tools/catalog.rs` 的 `build(browser, providers)` 在 `names.is_empty()` 分支中同时调用了 `remove("web_search")` 与 `remove("web_fetch")`。但 `web_fetch` 的实际实现（`sidecar/src/web_fetch.cpp`：`fetch_worker.py` + `curl` 回退 + SSRF 拦截）只依赖目标 URL，完全不调用任何 `ISearchProvider` 或搜索密钥。
2. `openspec/specs/web-search/spec.md` 明确要求无可用搜索后端时 `web_search` 不得出现在发给模型的工具定义中；`catalog/tests.rs` 中 `rc5_tool_discovery_fails_closed_per_feature_and_never_probes_a_chat_context` 当前顺带断言了 `web_fetch` 在 `ensure_search_infra` 失败时也被移除，需要按新契约同步更新。
3. `sidecar/src/search_provider.cpp` 的 `dispatch_web_search` 在 `all_providers.empty()` 时仅返回 `"No search providers configured"`，在 `selected.empty()` 时仅返回 `"None of the requested providers are configured"`；用户或诊断者在日志/卡片里看不到支持哪些后端或当前哪些后端可用。

## Goals / Non-Goals

- **Goals**：
  - 无任何搜索后端配置（甚至 `ensure_search_infra` 失败）时，`web_fetch` 依然保留在动态目录中并可按模板勾选与工作授权正常使用；
  - `web_search` 严格维持“无可用后端时不暴露给模型”的约束；
  - 在 `template.list` 的只读 `toolStates` 与 `dispatch_web_search` 的报错文案中提供清晰、脱敏、可执行的后端配置说明；
  - 同步更新 `Docs/user-guide/tools-web.md`，保证用户文档与产品行为一致。
- **Non-Goals**：
  - 不新增任何搜索服务商或免费抓取式搜索引擎；
  - 不修改 `web_fetch` 的 SSRF 黑名单、超时、体积限制或 Python/curl 抓取逻辑；
  - 不新增 UI 表单、设置页按钮或交互弹窗。

## Decisions

1. **工具目录解耦（`catalog.rs::build`）**：
   - 仅当 `names.is_empty()` 时移除 `web_search`，不再移除 `web_fetch`。
   - `BASE`（冷启动默认目录）同样保留 `web_fetch`、隐藏 `web_search`（搜索可用性仍待 `discover` 探测完成后生效）。
   - `catalog::discover` 中若 `ensure_search_infra` 失败，仅意味着搜索后端清单为空（隐藏 `web_search`），不得连带屏蔽 `web_fetch`。
2. **`template.list` 只读 `toolStates` 诊断（`templates.rs`）**：
   - 在计算模板只读 `toolStates` 时，补充 `web_search` 状态条目：当 `tools::catalog::available("web_search")` 为假时，标记 `available: false`、`enabled: false`、`reason: "未配置可用搜索后端（支持 deepseek、zhipuai、kimi）"`；当可用时按模板实际勾选反映 `available: true` 与 `enabled`。
   - 不改动模板存储格式、不向模型额外暴露未勾选或不可用工具。
3. **侧车错误文案兼容增强（`search_provider.cpp::dispatch_web_search`）**：
   - `all_providers.empty()` 返回保留前缀 `"No search providers configured"`，追加 `": configure search.deepseek, search.zhipuai, or search.kimi in config.json"`，确保任何按前缀匹配的既有测试与文档条目继续有效且信息完整。
   - `selected.empty()` 返回保留前缀 `"None of the requested providers are configured"`，追加 `"; available: <comma-separated names>"`，仅输出后端名（绝不输出密钥或 URL）。
4. **用户文档与测试**：
   - 更新 `Docs/user-guide/tools-web.md`，将“只有在配置搜索服务时 `web_search` 和 `web_fetch` 才会出现”改为明确区分：`web_fetch` 无需搜索密钥随时可用；`web_search` 需配置 `deepseek` / `zhipuai` / `kimi`。
   - 补齐 Rust 单测（`catalog/tests.rs`、`templates` 测试）与 C++ Catch2 测试（`search_provider` 测试），并在唯一开发版（`search` 配置为空的真实 dev 根）实测 `template.list` 诊断与 `web_fetch` 实际抓取本地受控测试页/公开只读响应及实窗截图。

## Risks / Trade-offs

- **既有测试预期变更**：`rc5_tool_discovery_fails_closed_per_feature_and_never_probes_a_chat_context` 原来把 `web_fetch` 列在搜索失败隐藏清单中；本变更需将该用例明确更新为断言 `web_search` 隐藏而 `web_fetch` 保持可用，同时不放宽 `browser_*`、`group_*`、`mcp__*` 的原有失败关闭边界。
- **SSRF 边界回归风险**：`web_fetch` 在无搜索配置场景下更容易被模型触发，因此须在实测与回归中复核 SSRF 拦截（如 `http://127.0.0.1`）继续生效。

## Acceptance & User Path

- **用户看到什么**：在未配置任何搜索 API Key 的情况下，用户在模板列表/CLI 中看到 `web_search` 明确标注未配置原因，在对话中贴入网页链接时模型可直接调用 `web_fetch` 抓取正文并答复，零额外配置步骤。
- **失败判据**：无搜索配置时 `web_fetch` 仍被隐藏、`web_search` 错误暴露给模型、`dispatch_web_search` 暴露任何配置密钥或破坏原有前缀、或唯一开发版未验证实际工具清单与窗口状态，均判整体失败。
