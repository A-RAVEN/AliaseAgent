> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。

## 1. 独立纯协议 Crate（`rust/music-generation`）与 ACE-Step 1.5 适配器

- [ ] 1.1 `[委派 AliasAgent 开发群]` 新建可选 workspace crate `rust/music-generation`（接入 `rust/Cargo.toml` 与 `core-host` 默认 feature `generation`），定义 `AdapterCapabilities`、请求/计划/状态/下载契约与 `acestep_v15` 纯协议构造/解析（纯 Rust 构造 RFC 7578 multipart 字节；显式声明 `styleReference=true`、`sourceAdaptation=true`、`rhythmControl=true`、`multiSource=false`、`textOnly=true`、`remoteCancel=false`、`asyncRecovery=true`；探测优先 `GET /v1/model_inventory` 并兼容 `GET /v1/models` 两种格式；严格隔离 `reference_audio` + `task_type=text2music` 与 `src_audio` + `task_type=cover|repaint`）。
- [ ] 1.2 `[委派 AliasAgent 开发群]` 编写 `rust/music-generation` 单元测试，覆盖：能力声明、`/v1/model_inventory` 与 `/v1/models`（含 OpenRouter `data[]`）双格式解析、风格参考 vs 源曲改编字段隔离、多来源超限拒绝、`/release_task` multipart 组装、`/query_result` 状态映射、同源 `/v1/audio?path=...` 校验与非同源链接拒绝。

## 2. 宿主配置、计划、受控异步作业与媒体闭环

- [ ] 2.1 `[委派 AliasAgent 开发群]` 在 `rust/core-host/src/native/store/config.rs` 与 `rpc.rs` 新增可选 `music_generation` 脱敏配置与桌面独占 RPC `music.generation.config.save` / `music.generation.probe`（不改 `config.save` 契约、不自动扫描本地端口、移动端 `config.get`/`music.generation.catalog` 脱敏隐藏 `baseUrl` 且桌面独占 RPC 不入 `check_mobile` 白名单返回 `-32601`）。
- [ ] 2.2 `[委派 AliasAgent 开发群]` 新增 `rust/core-host/src/native/music_jobs.rs` 并在 `store/database.rs` 建表 `music_plans`/`music_jobs`/`music_job_events`（含重启清理 `work_audit` 中 `tool='music_generate'`），实现 `music.generation.catalog`、`music.plan`、`music.generate`、`music.generation.list`、`music.generation.get`、`music.generation.cancel`、`music.generation.recover`：仅裁切授权区间 `[startMs, endMs)` 并在 `outboundSummary` 持久化实际上传字节数、落库 `(sid, clientSendId)` 幂等占位、`remoteCancel=false` 标 `cancel_unconfirmed`、恢复禁自动重投、经 `audio::probe` 校验写入 `audio_outputs`（放行 `text_only` 空 `origins=[]`，区分用户草稿与成员私有成品，支持本机私有试听与 `MusicPanel` 对比及原子分享）；在 `audio.rs` `audio.capabilities` 补充可选 `generationModule`/`generationStatus`。
- [ ] 2.3 `[委派 AliasAgent 开发群]` 在 `native/mod.rs`、`tool_definitions.json`、`tools.rs`、`store/video_tools.rs`、`store/template_fields.json`、`chat/model.rs`、`chat/work.rs`、`chat/ledger.rs` 完整注册默认关闭的 opt-in 群工具 `music_plan`、`music_generate`、`music_generation_status`、`music_generation_cancel`、`music_generation_recover`，保持旧模板默认集与 `cross_default` 不变；同步更新 `rust/core-host/src/bin/aliasagent/methods.json` 与 `rust/core-host/tests/fixtures/public_extensions_v1.json`。
- [ ] 2.4 `[委派 AliasAgent 开发群]` 补齐 Rust 核心协议回归测试（含 loopback mock HTTP 服务）：未配置/离线隔离、多来源不降级、修改来源后旧绑定失效、`text_only` 空 `origins` 落盘与分享、断线重连 `unknown` 禁重投、`remoteCancel=false` 诚实提示、损坏音频 `retrieval_failed` 恢复与私有隔离、移动端 `-32601` 与脱敏、关闭 `generation` feature 裸构建通过。

## 3. Web 桌面配置与群聊状态/对比界面

- [ ] 3.1 `[委派 AliasAgent 开发群]` 在 `web/src/protocol.ts` 与 `web/src/components/ProvidersPage.tsx` 新增桌面端「外部音乐生成服务」配置区（移动端隐藏，调用 `music.generation.config.save` 与 `music.generation.probe`，不自动探测未配置端口）。
- [ ] 3.2 `[委派 AliasAgent 开发群]` 新增 `web/src/components/MusicGenerationPanel.tsx` 并接入群聊原消息展示：单一清晰状态、本地计划来源与能力缺口展示、私有试听、点击复用 `MusicPanel` 与原参考选段 A/B 对比、显式恢复/分享按钮（移动端只读）；补充 Vitest 组件单测。

## 4. 真实用户路径验收与收尾

- [ ] 4.1 `[主 Agent 直做]` 校验构建清单与 `rust/music-generation` 依赖不含任何音乐生成模型权重、Python 运行时或部署脚本；先同步 `Docs/user-guide/audio.md` 与 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行全量离线门禁（Rust `-D warnings`、Web `tsc && vite build && vitest`、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`）。
- [ ] 4.2 `[主 Agent 直做]` 在唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）启动独立部署的本机 ACE-Step 1.5 HTTP 服务（`http://127.0.0.1:8001`）完成 CLI/宿主/GUI/真实外部服务闭环验收（报告中明确不冒充模型自主工具决策）并留存同根桌面截图与 `rustmobile` Android 15 模拟器只读截图：
  - **路径 A（多来源能力缺口与计划绑定）**：通过 `music.plan` 选 `theme.wav` 与 `variation.wav` 两段分别参考鼓点与音色，核实真实桌面列出两段与 `multiSource` 缺失提示、零外发请求；修改任一段后旧版本绑定失效。
  - **路径 B（真实单源风格参考成曲闭环）**：在开发版通过 `music.generation.config.save` 显式配置本机 `http://127.0.0.1:8001`（`acestep_v15`）并执行 `music.generation.probe` 确认发现模型；选 `theme.wav` 前段提交 `style_reference` 生成，依据作业 `outboundSummary` 核实实际上传裁切 WAV 字节数显著小于原全曲 `theme.wav`；异步轮询完成取回真实可播放 WAV，先在分享前核实跨群/他员私有隔离及 `MusicPanel` 两侧音源（新成曲 + 原参考选段）实际加载，再核实显式分享后群聊可见；停用配置后历史音频仍可播放且不影响本机 ACE-Step 进程。
  - **路径 C（移动端只读边界与脱敏）**：拉起 `rustmobile` Android 15 模拟器连接 `16706`，交付只读截屏核实设置页隐藏音乐生成配置表单，同时核实配对移动端调用桌面独占写 RPC 返回 `-32601` 且 `config.get`/`music.generation.catalog` 已脱敏内部 `baseUrl`。
- [ ] 4.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付、原始上下文与实窗证据后进入归档。
