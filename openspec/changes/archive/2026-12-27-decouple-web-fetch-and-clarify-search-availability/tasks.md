## 1. 实施前审查与准备

- [x] 1.1 启动独立只读子 Agent（`af338d97`）对本 change 执行前审并逐项修订工件（已将 `toolStates.web_search` 落点统一至 `video_tools.rs::resolve`、纳入 `store/tests.rs` 同步更新、修正 `sidecar/test/` 路径、补齐 `troubleshooting.md` 同步并将开发版 `web_fetch` 实测拆为公开 HTTPS 正例与 `127.0.0.1` SSRF 负例，并交回 `af338d97` 复核）。

## 2. 核心与侧车实现（优先交由 AliasAgent 开发群执行）

- [x] 2.1 修改 `rust/core-host/src/native/tools/catalog.rs` 的 `build`，在无可用搜索后端时仅移除 `web_search`、保留 `web_fetch`，确保 `BASE` 与 `discover` 均保持该契约（并同步在 `work/automatic.rs` 与 `work/surface.rs` 补齐 `web_fetch`/`web_search` 单人自动工作与多人未认领受锁能力披露）。
- [x] 2.2 修改 `rust/core-host/src/native/store/video_tools.rs`，新增纯函数 `web_search_state` 并在 `resolve` 中写入 5 字段只读 `toolStates["web_search"]`（同时服务 `template.list` 与 `member_info`，不加入 `NAMES`/`AUDIO`/`CROSS`/`toolOverrides` 或 `resolved["tools"]`）。
- [x] 2.3 修改 `sidecar/src/search_provider.cpp` 的 `dispatch_web_search`，保留 `No search providers configured` 与 `None of the requested providers are configured` 前缀并补充可配/当前可用后端名，严禁回显密钥。
- [x] 2.4 同步更新 `Docs/user-guide/tools-web.md` 与 `Docs/user-guide/troubleshooting.md`，准确区分 `web_fetch` 独立可用与 `web_search` 三家后端配置条件及新报错说明。

## 3. 确定性单元与协议回归

- [x] 3.1 更新 `rust/core-host/src/native/tools/catalog/tests.rs` 与 `rust/core-host/src/native/store/tests.rs`（`rc5_conditional_tool_catalog_agrees_across_cli_validation_and_model_definitions`），并新增 `web_search_state` 全部状态组合、`template.list` / `member_info` `toolStates` 一致性及 `web_fetch` 单人自动工作/多人披露单测，运行 `cargo test --workspace` 全绿无警告。
- [x] 3.2 在 `sidecar/test/search_provider_test.cpp` 补充 Catch2 断言验证 `dispatch_web_search` 无后端与不匹配后端的报错前缀、可用后端提示及配置密钥零回显，构建并运行 C++ Catch2 `~[live]` 与同步开发版 `sidecar.dll`。
- [x] 3.3 核对文档一致性：`Docs/user-guide/tools-web.md` 与 `Docs/user-guide/troubleshooting.md` 中描述的工具可用性、配置键（`search.deepseek` / `search.zhipuai` / `search.kimi`）与报错前缀在产品代码中可 grep 命中且与行为一致。

## 4. 唯一开发版真实路径验收与独立复审

- [x] 4.1 原地构建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + 同步 `sidecar.dll`），在未配置搜索密钥的 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`）：① 用 `template.list` 核对 `toolStates.web_search` 不可用原因与 `toolGroups` 含 `web_fetch`/不含 `web_search`；② 用官方 CLI 派生隔离网关测试模板（显式含 `web_fetch`，不改 `general`）并建独立单人群；③ 实测公开只读 HTTPS 网址（如 `https://example.com/`）抓取正例与 `http://127.0.0.1/` SSRF 拦截负例，经 `group.view` + `message.query(privateMemberId)` 核实原件上下文与工具调用，留存同窗只读 GUI 截图并保留原群聊天不删。
- [x] 4.2 同步回归手册（`python scripts/sync_regression_cases.py --check`）、源码检查（`python scripts/check_native_sources.py`）与 `openspec validate decouple-web-fetch-and-clarify-search-availability --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
