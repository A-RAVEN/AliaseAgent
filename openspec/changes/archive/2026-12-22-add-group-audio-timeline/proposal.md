## Why

把一段音乐或带声音的录像发进群后，用户希望从回答直接回听原片。现有视频读取能找画面，缺少能独立复用、面向音频采样点的读取接口。

## What Changes

- 将音频契约、解码和基础测量从宿主分离。核心只向能力模块提供获准的媒体范围，模块可以单独构建、测试、替换或停用。
- 群消息支持音频附件和播放器，视频无需手工拆音轨。声音事件可跳回原片和相邻画面。已有模板继承本地只读能力，按需原生回听，禁止默认转发给另一模型。
- 同一入口支持用户、CLI 与获准的群成员。保留历史、私有文件与成员权限边界。

## Capabilities

### New Capabilities

- `audio-module-contract` 独立模块、能力发现、版本与失效隔离。
- `group-audio-timeline` 原声、轨道、时间定位、回听与本地测量。

### Modified Capabilities

- `agent-template-management` 声明音频工具缺省与显式覆盖。
- `provider-model-discovery` 区分音频输入声明与实际路由。
- `video-understanding` 从声音事件定位原画面。

## Impact

第一项。影响 Rust 独立库、核心适配层、Web、网关请求和 CLI。现有 PC 已有 FFmpeg、桌面与 CLI。原生音频上游和真实成员本轮未确认，本地链路可独立使用。

参见[音乐设计](../../../../Docs/music-analysis.md)、[模块边界与验收依据](../../../../Docs/audio-modules.md)和[RealVoice 调研](../../../../Docs/realvoice-reference.md)。
