## Context

本地音频读取（`audio-local`）、音乐分析与 A/B 对比（`music-analysis`）、音符转写（`music-transcription`）与音频剪辑（`audio-edit`）均已归档，宿主也已在 `video_jobs.rs` 与 `audio_outputs.rs` 沉淀了成熟的异步生成作业与受控媒体交付模式。本设计将外部音乐生成以同一架构接入，并以独立部署的 **ACE-Step 1.5 REST API** 作为首个真实可验证外部后端。

## Goals / Non-Goals

- **Goals**：
  1. 将纯协议请求构造/响应解析与同源下载路径校验封装在独立可选 crate `rust/music-generation`（HTTP I/O 归宿主 `music_jobs.rs`），零数据库/聊天上下文/模型权重耦合；
  2. 以显式配置与显式能力声明区分「风格参考（`style_reference`）」「源曲改编（`source_adaptation`）」「纯文本（`text_only`）」与多来源需求；
  3. 仅裁切并上传已授权精确区间 `[startMs, endMs)`，提交前持久化幂等占位，支持断线恢复、重新取回与 `audio::probe` 校验后私有试听/原段对比/显式分享。
- **Non-Goals**：
  - 不在 AliasAgent 内打包、下载、启动、停止或监控 ACE-Step 或任何音乐模型推理进程；
  - 不自动探测本机 8001 等端口或自动改写模式/自动重试计费生成；
  - 不修改既有 `config.save` 的 `providers` 整表替换契约。

## Decisions

### 1. 独立纯协议 Crate `rust/music-generation` 与 ACE-Step 1.5 映射

`rust/music-generation` 仅依赖 `serde`/`serde_json`/`audio-contract`，由纯 Rust 构造 RFC 7578 `multipart/form-data` 请求体字节（无需给 `core-host` 的 `reqwest` 额外启用 `multipart` feature），实际 HTTP 收发由宿主 `music_jobs.rs` 执行。
- `AdapterCapabilities`：`style_reference`、`source_adaptation`、`rhythm_control`、`multi_source`、`text_only`、`remote_cancel`、`async_recovery`、`supported_formats`（`wav`/`mp3`/`flac`）。
- 首个实现 **`acestep_v15`**（经实核本机 `E:\AI-Tools\ACE-Step-1.5` 源码契约）：
  - 声明：`style_reference=true`、`source_adaptation=true`、`rhythm_control=true`（`bpm`/`time_signature`/`key_scale`）、`multi_source=false`、`text_only=true`、`remote_cancel=false`（上游无 `/cancel` 路由）、`async_recovery=true`。
  - 健康与模型发现：仅在 `music.generation.probe` 被主动调用时依次请求 `GET /health` 与 **`GET /v1/model_inventory`**（主模型清单，兼容回退 `GET /v1/models` 并同时解析原生 `data.models` 与 OpenRouter `data[]` 两种结构，避免 `route_setup.py` 中 OpenRouter 路由抢先命中导致懒加载前误判无模型）。
  - 请求映射（`POST /release_task`）：
    - `style_reference`：`multipart/form-data`，上传已裁切选段至 `reference_audio`，`task_type="text2music"`，`audio_format="wav"`，附 `prompt`/`lyrics`/`bpm`/`key_scale`/`time_signature`/`audio_duration`/`thinking`/`model`；
    - `source_adaptation`：`multipart/form-data`，上传已裁切选段至 `src_audio`，`task_type="cover"`（附 `audio_cover_strength`）或 `task_type="repaint"`（附 `repainting_start`/`repainting_end`/`chunk_mask_mode="explicit"`）；
    - `text_only`：`application/json`，`task_type="text2music"`，不传音频；
    - 可选认证：配置了 `apiKey` 时走 `Authorization: Bearer <key>`，绝不落库明文或写入错误日志。
  - 轮询与取回：`POST /query_result`（`{"task_id_list": [remote_task_id]}`）解析 `status`（`0=running`, `1=succeeded`, `2=failed`）与 `result` JSON 中的同源 `/v1/audio?path=...` 相对路径，拒绝非同源 URL，再经 `GET /v1/audio?path=...` 下载音频字节。

### 2. 专用配置与探测 RPC（与 `config.save` 解耦、移动端 `-32601` 拦截与脱敏）

- `config.json` 新增顶层可选 `music_generation` 配置段；
- 新增仅本机桌面端专用的 `music.generation.config.save`（新增/修改/停用/删除后端，支持 `keepApiKey` 保留既有密钥，不碰 `config.save`）与 `music.generation.probe`（对指定已配置后端执行一次显式健康与模型探测，绝不扫描未配置端口）；
- `check_mobile` 白名单严格**不纳入** `music.generation.config.save`、`music.generation.probe`、`music.plan`、`music.generate`、`music.generation.cancel`、`music.generation.recover`（配对移动端调用统一返回 `-32601`，与 `codex.auth.*`/`feedback.*`/`group.workspace.merge` 保持一致）；
- `config.get` 与 `music.generation.catalog` 对配对移动端（`device.is_some()`）脱敏隐藏 `baseUrl`（内部主机/端口）与凭据字段，仅返回 `{ configured, enabled, adapter, label, capabilities }` 公共摘要。

### 3. 零冲突作业 RPC 与状态机

沿用 `video_jobs.rs` 模式，不与既有本地分析 `music.cancel` 冲突：
- `music.generation.catalog`、`music.plan`、`music.generate`、`music.generation.list`、`music.generation.get`、`music.generation.cancel`、`music.generation.recover`；
- `music.plan` 持久化 `music_plans` 表，绑定 `sources[{audioId, track, startMs, endMs, sha256, role, keep, change}]`、`mode`、`backendId`、`capabilityCheck`、`outboundSummary`（含拟裁切时长与区间）、`costSummary`、`planVersion`、`authBindingHash`；修改任一来源或模式即递增 `planVersion` 并令旧绑定失效；
- `music.generate` 复核权限、计划版本与来源可见性，经既有 FFmpeg 通道仅裁切 `[startMs, endMs)` 为临时 WAV 字节（并在作业持久化 `outboundSummary` 中记录实际裁切区间与上传字节数），在 `music_jobs` 按 `(sid, client_send_id)` 落库 `submitting` 占位后再发唯一一次请求；
- 重启时 `store/database.rs` 将残留 `work_audit` 中 `tool='music_generate'` 的 `started` 置为 `unknown`（与 `generate_video` 一致），断线恢复只按 `remote_task_id` 查证或重下，绝不自动重投；`remote_cancel=false` 后端调用取消时停止本地自动轮询并标 `cancel_unconfirmed` 诚实提示。

### 4. 媒体校验、所有权闭环与 `MusicPanel` 私有试听

- 下载字节经公开 `audio::probe(core, &bytes)`（及 RIFF/FLAC/MP3 头校验与体积上限）验证有效音轨后落盘：
  - **用户直接经 CLI/桌面发起**：落盘为本机草稿（`videos.session_id = NULL, author = NULL`），并写入 `audio_outputs`（`origins` 记录参考选段；`text_only` 允许 `origins = []`），用户可私有试听、`MusicPanel` A/B 对比并经 `group.send(videoIds)` 显式公开分享；
  - **群成员经 `music_generate` 工具发起**：落盘为成员私有成品（`videos.session_id = sid, author = member, message_id = NULL`）并绑定 `audio_outputs.execution`；扩展 `audio_outputs::sources` 放行合法 `origins = []`（保留非数组拒绝与跨群 `target != sid` 守卫），并在本机桌面上下文允许预览本群已生成 `music_jobs` 私有成品（对无权成员与跨群严格拒绝），经 `group_react` / `group_route` `attachment_ids` 显式分享。
- `audio.capabilities` 可选补充 `generationModule` / `generationStatus` 以反映 `generation` feature 启停状态。

### 5. Opt-in 成员工具注册清单

新增默认关闭的 opt-in 群工具 `music_plan`、`music_generate`、`music_generation_status`、`music_generation_cancel`、`music_generation_recover`，完整注册于 `tool_definitions.json`、`store/template_fields.json`、`store/video_tools.rs`（同步排除于 `cross_default` `ordinary` 与旧模板默认集）、`tools.rs`、`chat/model.rs`（含单聊过滤与 `wait_for_tool`）、`chat/work.rs`、`chat/ledger.rs`，并同步 `bin/aliasagent/methods.json` 与 `tests/fixtures/public_extensions_v1.json`。

## Risks / Trade-offs

- **本机 8 GB 显存下 ACE-Step 推理耗时**：首次懒加载模型可能需 20–60 秒，轮询超时有界且可由 `music.generation.recover` 续查，绝不因超时重投。
- **ACE-Step 1.5 不支持双音频独立多源与远端取消**：在能力声明与 UI/CLI 状态中如实暴露 `multiSource=false` 与 `remoteCancel=false`。

## Migration Plan

- SQLite 增量建表 `music_plans`、`music_jobs`、`music_job_events`（`CREATE TABLE IF NOT EXISTS`）；
- 禁用 `generation` feature 或不配置 `music_generation` 时，核心、CLI、Web 与既有本地音乐功能行为不变。
