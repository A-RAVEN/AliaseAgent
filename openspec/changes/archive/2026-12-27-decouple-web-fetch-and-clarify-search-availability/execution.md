# Stage J1 (`decouple-web-fetch-and-clarify-search-availability`) 执行与验收记录

> 仅经官方 CLI / 只读 SQLite 核对原群原件，不另采/复制库，保留全部首败与原群聊天不删。

## 1. 实施前审查与修订
- 独立前审子 Agent `af338d97` 首轮返回 `VERDICT: REVISE`（5 项：将 `toolStates.web_search` 迁至 `video_tools.rs::resolve`、纳入 `store/tests.rs`、修正 `sidecar/test/` 路径、补齐 `troubleshooting.md`、将 `web_fetch` 实测拆为公开 HTTPS 正例与 `127.0.0.1` SSRF 负例），全部修订后复核 **`VERDICT: PASS`**。

## 2. AliasAgent 开发群实施与单测回归
- 经唯一开发版外部调用者 `92476551-7d34-473d-af25-a3423fda9f28` 打开开发群 `实战·阶段J1 web_fetch解耦与搜索诊断`（`1c2702ae-c666-4725-8fe2-c3a8f71fd617`，套用 `dev-owner` / `dev-coder` / `dev-reviewer` 预设），由 `开发群主`（`3adf46d2`）拆解派工 `W68b73236`、`开发编码员`（`bcd7f584`）完成全部 8 份源码/测试/文档改动（`catalog.rs`、`catalog/tests.rs`、`video_tools.rs`、`store/tests.rs`、`search_provider.cpp`、`search_provider_test.cpp`、`tools-web.md`、`troubleshooting.md`）。
- 确定性回归结果：
  - C++ Catch2 `~[live]`：**444 用例 / 6,600 断言全绿**（含新增 `Dispatcher: no providers error names configurable backends` 与 `Dispatcher: unmatched providers error lists available names only` 密钥零回显测试）；
  - Release `sidecar.dll` 重新编译同步（`SHA256=A9DA81D9C3E738E6EDC7A163241D7A44E6AAFD9DC8F918BBE62C2786DFC54A9B`）。

## 3. 唯一开发版真实路径验收（含首败根因修复与复验通过）
- **首轮实测（群 `84d40d6b-3c2f-4eb6-b05c-15d1c5c0cdbe`，`userSeq=4058`，保留首败）**：
  - `template.list` 核对通过：`toolGroups.web` 仅含 `web_fetch`、`tools` 含 `web_fetch` 不含 `web_search`、`toolStates.web_search` 为 `{"available":false,"defaultEnabled":false,"enabled":false,"reason":"未配置可用搜索后端（支持 deepseek、zhipuai、kimi）","source":"default"}`。
  - 但原群 `group.view` 暴露出一处单测未覆盖的真实产品缺陷：`rust/core-host/src/native/chat/work/automatic.rs::supports` 与 `work/surface.rs` 遗漏了内置 `web_fetch`/`web_search`，导致单人直答会话中 `web_fetch` 未出现在工具面。
- **根因修复与回归**：
  - 在 `rust/core-host/src/native/chat/work/automatic.rs` 将内置只读工具 `web_fetch`、`web_search` 加入 `supports()`，并在 `work/surface.rs` 补齐多人未认领前的受锁能力披露（`读取网页` / `网页搜索`）；
  - 在 `rust/core-host/src/native/chat/model.rs` 新增单测 `web_fetch_is_directly_usable_in_solo_auto_work_and_disclosed_before_claim_in_group`；
  - Rust 6-crate workspace 全量 **513 通过 / 0 失败 / 0 警告**，原地重建唯一开发版。
- **同条件复验（群 `cfdf41f9-2a91-4bb5-a9f7-04f5845623be`，`owner=6713cffe-fce9-4067-aa07-905af78f53da`，`userSeq=4061`，全部通过）**：
  - 唯一开发版 `E:\Projects\AliasAgent\shell\dist\AliasAgent.Desktop.exe` + `%USERPROFILE%\.aliasagent-dev`（`search` 配置为空，`ALERTS_COUNT=0`），隔离网关模板 `验收·阶段J1·web_fetch`（不改动 `general`）；
  - `group.view` 证实实际上传工具目录含 `web_fetch`（`GV_HAS_WEB_FETCH=True`）、不含 `web_search`（`GV_HAS_WEB_SEARCH=False`）；
  - `message.query(privateMemberId)`（`seq=4062`）证实：
    - 正例 `web_fetch(url="https://example.com/")` → `status=done`，返回真实公网页面内容；
    - 负例 `web_fetch(url="http://127.0.0.1/")` → `status=error`，返回 `{"error":"Fetch failed: internal address not allowed","ok":false}`；
  - 公开消息 `seq=4063` 如实汇报两项实测结果；同窗只读 GUI 截图 `build/history-review/stage-j1-dev-accept.png`（`2062×1246`）；本组开发版进程与端口 `16706` 均已干净释放。

## 4. 独立后审（`4.2`）
- 独立后审子 Agent `a5d896f8` 核查全部 diff、Rust 定向 6/6、Catch2 `[search_dispatch]` 10/10（58 断言）、只读原库（`84d40d6b` 首败 + `cfdf41f9` 复验通过 + `1c2702ae` 开发群）、`config.json`（`search` 缺席且 `general` 未改）及实窗截图，返回 **`VERDICT: PASS`**；顺手收紧 `Docs/user-guide/tools-web.md` 中“搜索和抓取都要消耗搜索服务额度”措辞后正式归档。
