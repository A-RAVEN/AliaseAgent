## Why

当前 `rust/core-host/src/native/tools/catalog.rs` 在没有配置任何搜索后端（`deepseek` / `zhipuai` / `kimi`）时，除了隐藏 `web_search`，还顺带把不依赖任何搜索密钥的 `web_fetch` 一并移除了。这导致未购买付费搜索密钥、或未使用官方 DeepSeek 搜索端点的用户，连把明确网址贴进聊天让模型抓取正文都做不到；同时当搜索后端未配置或请求了不可用后端时，`template.list` / `member_info` 与侧车报错缺少可执行的中文指引。

## What Changes

- 将 `web_fetch` 的工具可见性与搜索后端解耦：即使 `search` 未配置或所有搜索后端不可用（包括 `ensure_search_infra` 失败），`web_fetch` 仍保留在工具目录（含冷启动 `BASE` 与 `discover`）中，继续受既有的 SSRF 拦截、Python/curl 回退、模板工具勾选与工作授权约束。
- 保持 `web_search` 在无可用搜索后端时**不出现在模型工具定义中**（不暴露注定失败的工具），同时在两处提供清晰的诊断指引：
  - `sidecar/src/search_provider.cpp`：`dispatch_web_search` 在无可用后端或所选后端均未配置时，保留原有英文错误前缀以兼容既有调用方/测试，并补充可配后端清单（`deepseek`、`zhipuai`、`kimi`）或当前实际可用后端名，绝不泄漏密钥。
  - `rust/core-host/src/native/store/video_tools.rs`（`resolve` 共享函数，同时服务 `template.list` 与 `chat/model/media.rs::member_info`）：为只读 `toolStates` 补充 `web_search` 5 字段条目（不把 `web_search` 加入 `NAMES`/`AUDIO`/`CROSS` 或 `toolOverrides` 校验，也不改变已保存的 `tools` 列表与模型权限边界）。
- 同步更新面向用户的 [联网工具指南](../../../Docs/user-guide/tools-web.md) 与 [故障排查](../../../Docs/user-guide/troubleshooting.md)，明确 `web_fetch` 无需搜索密钥即可单独使用，并统一 `web_search` 的三家可配后端与报错说明。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `web-fetch`：明确 `web_fetch` 的工具可用性不依赖付费或服务端 `web_search` 后端配置。
- `web-search`：保留“无可用后端时模型侧隐藏 `web_search`”的不变式，补充模板与成员只读 `toolStates.web_search` 诊断及侧车错误中的可执行指引。

## Impact

- 涉及 `rust/core-host/src/native/tools/catalog.rs`（及 `catalog/tests.rs`）、`rust/core-host/src/native/store/video_tools.rs`、`rust/core-host/src/native/store/tests.rs`、`sidecar/src/search_provider.cpp`、`sidecar/test/search_provider_test.cpp`、`Docs/user-guide/tools-web.md` 与 `Docs/user-guide/troubleshooting.md`。
- 用户体验：未配置搜索密钥时，用户仍可直接粘贴公开网页链接让模型调用 `web_fetch` 阅读正文，无需额外配置或操作；在模板/CLI 查 `toolStates` 时一眼看清 `web_search` 不可用原因，无需理解内部探测逻辑；不新增任何按钮、表单或审批弹窗。
- 适合优先通过 AliasAgent `1.8.2` 开发群（`dev-owner` + `dev-coder` + `dev-reviewer`）完成代码实现、单测与只读审查，再由外部主 Agent 在唯一开发版完成原地构建、实窗验收与独立复审。
