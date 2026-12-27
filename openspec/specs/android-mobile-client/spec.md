# android-mobile-client Specification

## Purpose
明确 Android 客户端的安装、配对、连接恢复和移动操作边界，确保手机只访问已获授权的桌面资源。
## Requirements
### Requirement: 通过 APK 安装与首次扫码

系统 SHALL 提供可侧载的 Android APK 与桌面启动图标。应用 SHALL 在首次启动时提供「扫码连接电脑」，仅在用户发起扫描时请求相机权限，接受桌面当前生成的 HTTPS 配对二维码。

#### Scenario: 从已有浏览器配对迁入 APK
- **WHEN** 用户已用手机浏览器连接同一 PC，首次打开 APK 并扫描该 PC 的有效二维码
- **THEN** APK 通过 PC 网关取得自己的设备授权并显示同一份会话列表，浏览器配对仍可用

#### Scenario: 相机不可用或扫码失败
- **WHEN** 用户拒绝相机权限、取消扫描、扫到普通链接或使用已过期的一次性码
- **THEN** 应用根据结果返回连接页或说明重试方式，允许再次扫码，并保留之前成功连接的电脑

### Requirement: 记住入口并恢复聊天

应用 SHALL 仅在配对成功后保存该电脑的 HTTPS origin，通过 WebView 保留设备授权。冷启动和返回前台 SHALL 使用当前保存的入口，区分网络中断和授权失效。

#### Scenario: 手机应用和 PC 分别重启
- **WHEN** 用户配对后结束 APK 进程，重启 PC 上的 AliasAgent，待同一固定域名恢复后再次点手机图标
- **THEN** 有效设备授权可自动续期，手机直接看到原 PC 上的会话，无需再次扫描

#### Scenario: 短暂离线后重试
- **WHEN** 冷启动时手机断网或 PC 离线，随后恢复网络与原入口
- **THEN** 页面提示暂时无法连接，用户可重试原地址，恢复后继续使用有效配对；前台恢复不自动重发聊天消息

#### Scenario: 设备被撤销或临时域名变动
- **WHEN** PC 撤销该设备或设备授权到期
- **THEN** 聊天内容退出并显示重新扫码入口；若旧临时地址已经不可达，用户也能在连接失败页主动扫描新地址

#### Scenario: 切换电脑
- **WHEN** 已配对用户扫描另一台 PC 的有效配对码
- **THEN** 新电脑授权成功后，后续启动进入新电脑；若配对失败或用户取消，原电脑仍可打开

### Requirement: 复用 PC 移动界面与 Android 导航

应用 SHALL 通过同源 WebView 提供现有移动聊天功能，会话、工具执行和工作目录由 PC 管理。Android 返回键 SHALL 遵循移动页面导航，聊天中的外部来源链接 SHALL 在系统浏览器打开。

#### Scenario: 从群文件预览返回
- **WHEN** 用户在 APK 的群聊里打开已分享文件，然后连续使用系统返回
- **THEN** 先关闭预览并恢复原群聊，再返回会话列表；在根页面返回手机桌面后，再次启动仍可使用原配对

#### Scenario: 桌面与手机共用会话
- **WHEN** 用户在手机创建单成员群并发送消息，随后在已有群聊中发言
- **THEN** 桌面显示两个群的对应消息，手机能看到 PC 返回的回复、工具记录和引用

### Requirement: 配对链接与 WebView 权限边界

应用 SHALL 校验配对链接的来源、路径、片段与证书；一次性码及设备凭据 SHALL 仅用于对应入口的配对流程。已配对设备 SHALL 仅使用移动端明确允许的配置管理能力，沿用当前环境的权限、资源边界及脱敏规则。用户从系统选择器选中的手机文件可供当前操作上传。

#### Scenario: 无效目标或跨域跳转
- **WHEN** 用户扫入非 HTTPS、本地文件、伪装的 cpolar 域名或证书无效的地址，或有效页面试图重定向至其它站点
- **THEN** 应用不向该目标发送配对凭据，不将该目标保存为电脑入口，用户仍可重新扫描

#### Scenario: 保留可诊断信息
- **WHEN** 扫码后查看应用设置、可导出的日志或恢复活动所用的数据
- **THEN** 其中不含完整配对链接、一次性码或设备 Cookie；再次启动使用已保存的入口和 WebView 私有授权

### Requirement: Audio/video file picker support and WebView crash/recreation safety
Android `ImageSelection` and `MainActivity` SHALL accept WebView file chooser requests for supported audio and video uploads (`video/mp4`, `.mp4`, `.wav`, `.flac`, `.mp3`, `audio/*`, `video/*`) in addition to `image/*`, while continuing to reject `*/*`, empty type lists, and non-media types or `content://` results whose MIME type does not match the requested media category. `MainActivity.onRenderProcessGone` SHALL destroy and clear `previousPage` if the backgrounded page's renderer terminates, and `MainActivity` SHALL reset `imageRequestActive` whenever no active `imageResult` callback exists so Activity recreation or cancellation cannot permanently block file selection.

#### Scenario: Audio and video chooser requests are accepted while arbitrary file types remain blocked
- **WHEN** WebView triggers `onShowFileChooser` with `acceptTypes = ["video/mp4", ".mp4", ".wav", ".flac", ".mp3"]`
- **THEN** `ImageSelection` accepts the request as a media picker and validates returned `content://` URIs against supported audio/video MIME types
- **AND** requests with `["*/*"]` or `["image/*", "text/plain"]` remain rejected.

#### Scenario: Crashed previousPage renderer is cleaned up cleanly
- **WHEN** `onRenderProcessGone` fires for `previousPage` while switching computers
- **THEN** `MainActivity` destroys and clears `previousPage` without leaving a dead WebView reference or crashing on subsequent restore.

