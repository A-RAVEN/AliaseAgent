## Why

用户希望参考原曲某一段的音色、律动或编配另写新旋律，而仅把曲风转述成文字会丢失原声细节，还容易误走保留原旋律的改编入口。同时仓库中本地音乐分析、对比、转写与剪辑均已落地，但长期缺少可验证的外部音乐生成服务适配。现在可通过显式配置的独立本地/远端 **ACE-Step 1.5 HTTP REST API**（或未来同类外部音乐生成服务）打通「选段计划 → 受控提交 → 异步追踪/恢复 → 私有试听与原段 A/B 对照 → 显式群内分享」闭环。

## What Changes

- **独立可插拔协议库（`rust/music-generation`）**：在 Cargo workspace 新增可选 crate `rust/music-generation`（受 `core-host` 默认 feature `generation` 控制，关闭后不影响聊天与既有本地音频功能），定位为纯协议请求构造/响应解析/同源下载路径校验库（实际 HTTP I/O 由 `core-host` 宿主执行，纯字节构造 `multipart/form-data` 零新增 `reqwest` feature）。首个真实适配器实现 **ACE-Step 1.5 REST API**（`GET /health`、优先 `GET /v1/model_inventory` 并兼容 `GET /v1/models`、`POST /release_task` multipart/form-data、`POST /query_result`、`GET /v1/audio?path=...`）。
- **严格零内置边界**：主程序、CLI 与构建清单绝不包含、下载、部署、自动探测、启动或停止任何音乐生成模型权重或 Python/推理环境；所有外部服务（含本机自部署 `http://127.0.0.1:8001`）一律通过专用桌面端配置 RPC 显式配置接入。
- **能力声明与本地创作计划（`music.plan`）**：适配器显式声明 `styleReference`、`sourceAdaptation`、`rhythmControl`、`multiSource`、`textOnly`、`remoteCancel`、`asyncRecovery`（如 `acestep_v15` 声明 `styleReference=true`、`sourceAdaptation=true`、`rhythmControl=true`、`multiSource=false`、`remoteCancel=false`、`asyncRecovery=true`）。`music.plan` 纯本地生成并持久化带版本号与来源授权哈希的创作计划，能力不足时标明缺口并保留可修改计划，绝不暗中降级、丢弃来源或发请求。
- **宿主受控作业与媒体闭环（`music_jobs.rs`）**：提供与既有 `config.save` 及本地分析 `music.cancel` 零冲突的专用 RPC、等价 CLI 与默认关闭的 opt-in 群工具（`music.generation.config.save`、`music.generation.probe`、`music.generation.catalog`、`music.plan`、`music.generate`、`music.generation.list`、`music.generation.get`、`music.generation.cancel`、`music.generation.recover`）；提交前仅裁切并上传已授权选段 `[startMs, endMs)`、先写 `submitting` 占位再发唯一一次上游请求，取回媒体经 `audio::probe` 校验后写入 `audio_outputs`（明确区分用户草稿与成员私有成品，并放行 `text_only` 无源生成的空 `origins`），支持私有试听、`MusicPanel` A/B 对比与原子分享。
- **极简桌面配置与原消息状态展示**：桌面端 `ProvidersPage` 增加外部音乐生成服务配置段（仅本机写、配对移动端隐藏且 `check_mobile` 返回 `-32601` 拦截桌面独占方法并脱敏内部端点），群聊原消息处给出单一清晰状态、试听/对比与恢复/分享入口。

## Capabilities

### New Capabilities

- `reference-music-generation`：外部音乐生成服务显式配置与探测、适配器能力协商、本地创作计划（`music.plan`）、受控异步提交/恢复、有效成曲校验与原声 A/B 对照交付。

### Modified Capabilities

- `audio-module-contract`：扩展可选音频模块注册，确保 `music-generation` 可独立构建与停用且不破坏既有核心与音频功能。
- `mobile-remote-access`：明确外部音乐生成配置写入/探测与计划/提交/取消/恢复为本机桌面独占 RPC（不在 `check_mobile` 白名单，统一返回 `-32601`），并对移动端响应脱敏本机内部端点与凭据元数据。

## Impact

- **Rust**：新增 `rust/music-generation/`；修改 `rust/Cargo.toml`、`rust/core-host/Cargo.toml`、`rust/core-host/src/native/{mod.rs,music_jobs.rs,audio.rs,audio_outputs.rs,video.rs,rpc.rs,tools.rs,tool_definitions.json,store/config.rs,store/database.rs,store/video_tools.rs,store/template_fields.json,chat/model.rs,chat/work.rs,chat/ledger.rs}`、`rust/core-host/src/bin/aliasagent/methods.json`、`rust/core-host/tests/fixtures/public_extensions_v1.json`。
- **Web**：修改 `web/src/protocol.ts`、`web/src/components/ProvidersPage.tsx`，新增 `web/src/components/MusicGenerationPanel.tsx`（及对应 Vitest 单测）。
- **文档与测试**：同步 `Docs/user-guide/audio.md` 与 `Docs/Regression/`（先同步再跑 `sync_regression_cases.py --check`）。

参见 [音乐设计](../../../Docs/music-analysis.md) 与 [模块边界与验收依据](../../../Docs/audio-modules.md)。
