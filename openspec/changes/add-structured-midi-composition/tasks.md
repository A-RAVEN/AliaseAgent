## 1. 纯 Rust 结构化 MIDI 编译器（`rust/music-transcription`）

- [ ] 1.1 `[委派 AliasAgent 开发群]` 新增 `rust/music-transcription/src/compose.rs` 并在 `lib.rs` 导出：实现 `MidiScoreSpec` 解析（音名/MIDI 编号、和弦、鼓轨通道 10、CC64/CC7/CC10/CC11、BPM/拍号）、Format 1 标准 `.mid` 生成与基于既有 `.mid` 字节的按轨/按小节局部替换。
- [ ] 1.2 `[委派 AliasAgent 开发群]` 编写 `compose.rs` 单元测试：多轨往返解析、音名转换、和弦展开、鼓通道 10 映射、局部小节替换保留未改动小节、非法音名/空轨/越界参数拒绝。

## 2. 宿主 RPC、opt-in 工具、溯源放行与可选 FluidSynth 渲染

- [ ] 2.1 `[委派 AliasAgent 开发群]` 更新 `rust/core-host/src/native/audio_outputs.rs` 放行合法原创空 `origins = []`（保持非数组与跨群拒绝）及修订调用方自有未分享私有 `.mid` 草稿；在 `transcription.rs`、`rpc.rs`、`store/config.rs` 接入桌面独占 RPC `music.compose`、`music.midi.render(midiId)`、`music.midi.setPreviewConfig`（不入 `check_mobile` 白名单返回 `-32601`；`config.get` 对 `device.is_some()` 脱敏隐藏 `midi_preview` 路径；`Config::normalize` 仅做结构校验不查磁盘存在性；渲染经无 shell 30s 超时子进程与 `audio::probe` 校验）。
- [ ] 2.2 `[委派 AliasAgent 开发群]` 在 `tool_definitions.json`、`store/template_fields.json`、`store/video_tools.rs`（含 `choices()` 排除）、`chat/model.rs`、`chat/model/media.rs`（可选 `baseMidiId` 分支且强制活跃工作授权）、`chat/work/proof.rs` 注册默认关闭的 opt-in 群工具 `music_compose_midi`；同步更新 `rust/core-host/src/bin/aliasagent/methods.json` 与 `rust/core-host/tests/fixtures/public_extensions_v1.json`。
- [ ] 2.3 `[委派 AliasAgent 开发群]` 补齐 Rust 核心集成测试：多轨创作→未分享草稿局部修订→显式分享与跨群/他员私有拒绝、未配置 `midi_preview` 时 `compose(renderPreview:true)` 降级与 `midi.render` 报错、删除 `.sf2` 后 `Config::normalize` 仍正常启动、可控替身脚本验证渲染超时/校验边界、移动端 `-32601` 与 `config.get` 脱敏。

## 3. 真实用户路径验收与收尾

- [ ] 3.1 `[主 Agent 直做]` 先同步 `Docs/user-guide/audio.md` 与 `Docs/Regression/`（`python scripts/sync_regression_cases.py`），再运行全量离线门禁（Rust `-D warnings` 全测、`openspec validate --strict`、`sync_regression_cases.py --check`、`check_native_sources.py`），确认 Web 零修改。
- [ ] 3.2 `[主 Agent 直做]` 在唯一开发版（`16706`、`%USERPROFILE%\.aliasagent-dev`）完成真实用户路径验收并留存桌面与 `rustmobile` Android 15 模拟器双端只读截图：
  - **CLI 编曲与修订**：经 `music.compose` 创建含旋律/和弦/通道 10 鼓轨的 `.mid`，再用 `baseMidiId` 局部替换第 3–4 小节，核实第 1–2 小节不变、`video.read` 字节可被标准 MIDI 解析且显式分享后在开发版群聊附件卡片可见可下载；
  - **群成员工具真实路径**：在开放 `music_compose_midi` 的验收群中由真实网关模型调用 `music_compose_midi` 产出并显式分享 `.mid`，对照原群真实上下文核实工具调用与附件归属；
  - **降级与移动端边界**：核实未配置 `midi_preview` 时 `music.midi.render` 报错且 `compose(renderPreview:true)` 照常产出 `.mid`；拉起 `rustmobile` 连接 `16706` 交付只读截图并核实移动端调用写 RPC 返回 `-32601` 且 `config.get` 脱敏隐藏本机路径。
- [ ] 3.3 `[主 Agent 直做]` 派未参与实施的子 Agent 独立复审最终交付后归档。
