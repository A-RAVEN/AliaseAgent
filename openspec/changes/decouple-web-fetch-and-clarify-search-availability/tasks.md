## 1. 实施前审查与准备

- [ ] 1.1 启动独立只读子 Agent 对本 change（`proposal.md`、`design.md`、`specs/`、`tasks.md`）对照现行代码与主规格执行前审，核实无跨变更冲突与遗漏并修订工件。

## 2. 核心与侧车实现（优先交由 AliasAgent 开发群执行）

- [ ] 2.1 修改 `rust/core-host/src/native/tools/catalog.rs` 的 `build`，在无可用搜索后端时仅移除 `web_search`、保留 `web_fetch`，确保 `BASE` 与 `discover` 均保持该契约。
- [ ] 2.2 修改 `rust/core-host/src/native/store/templates.rs`，在 `template.list` 的只读 `toolStates` 中补充 `web_search` 可用性与未配置原因（指明 `deepseek` / `zhipuai` / `kimi`），不放宽模型侧工具暴露。
- [ ] 2.3 修改 `sidecar/src/search_provider.cpp` 的 `dispatch_web_search`，保留 `No search providers configured` 与 `None of the requested providers are configured` 前缀并补充可配/当前可用后端名，严禁回显密钥。
- [ ] 2.4 同步更新 `Docs/user-guide/tools-web.md`，准确区分 `web_fetch` 独立可用与 `web_search` 后端配置条件及新报错说明。

## 3. 确定性单元与协议回归

- [ ] 3.1 更新 `rust/core-host/src/native/tools/catalog/tests.rs` 并新增模板 `toolStates.web_search` 单测，验证无搜索后端时 `web_fetch` 保留、`web_search` 隐藏且 `toolStates.web_search` 给出脱敏中文说明，运行 `cargo test --workspace` 全绿无警告。
- [ ] 3.2 在 `sidecar/tests/` 补充 Catch2 断言验证 `dispatch_web_search` 无后端与不匹配后端的报错前缀、可用后端提示及零密钥回显，构建并运行 C++ Catch2 `~[live]` 与同步开发版 `sidecar.dll`。
- [ ] 3.3 核对文档一致性：`Docs/user-guide/tools-web.md` 中描述的工具可用性、配置键（`search.deepseek` / `search.zhipuai` / `search.kimi`）与报错前缀在产品代码中可 grep 命中且与行为一致。

## 4. 唯一开发版真实路径验收与独立复审

- [ ] 4.1 原地构建唯一开发版（`E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe` + 同步 `sidecar.dll`），在未配置搜索密钥的 `%USERPROFILE%/.aliasagent-dev` 下持续监控 stderr `desktop.alert`（须 `ALERTS=0`），通过官方 CLI 核对 `template.list` 中 `toolStates.web_search` 原因与真实群对话上下文目录（`web_search` 缺席、`web_fetch` 存在且可被真实网关模型按需调用/SSRF 拦截生效），留存同窗只读 GUI 截图并保留原群聊天不删。
- [ ] 4.2 同步回归手册（`python scripts/sync_regression_cases.py --check`）、源码检查（`python scripts/check_native_sources.py`）与 `openspec validate decouple-web-fetch-and-clarify-search-availability --strict`，由未参与实施的独立子 Agent 完成交付复审并获 `VERDICT: PASS`。
