# android-mobile-client

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-12a85397ef168ce8.0fe1752b2a86d699 从已有浏览器配对迁入 APK

**通过 APK 安装与首次扫码** · 主规格

- **WHEN** 用户已用手机浏览器连接同一 PC，首次打开 APK 并扫描该 PC 的有效二维码
- **THEN** APK 通过 PC 网关取得自己的设备授权并显示同一份会话列表，浏览器配对仍可用

### S-0ff1879e50c451fc.759d844fa6bdee19 相机不可用或扫码失败

**通过 APK 安装与首次扫码** · 主规格

- **WHEN** 用户拒绝相机权限、取消扫描、扫到普通链接或使用已过期的一次性码
- **THEN** 应用根据结果返回连接页或说明重试方式，允许再次扫码，并保留之前成功连接的电脑

### S-349604b8a2f8da3a.a565f2c4cf59fda9 手机应用和 PC 分别重启

**记住入口并恢复聊天** · 主规格

- **WHEN** 用户配对后结束 APK 进程，重启 PC 上的 AliasAgent，待同一固定域名恢复后再次点手机图标
- **THEN** 有效设备授权可自动续期，手机直接看到原 PC 上的会话，无需再次扫描

### S-9e978749f0b6aaa1.2ec906d595cfd0eb 短暂离线后重试

**记住入口并恢复聊天** · 主规格

- **WHEN** 冷启动时手机断网或 PC 离线，随后恢复网络与原入口
- **THEN** 页面提示暂时无法连接，用户可重试原地址，恢复后继续使用有效配对；前台恢复不自动重发聊天消息

### S-7a3871e1a84667bc.a981b3539f44de15 设备被撤销或临时域名变动

**记住入口并恢复聊天** · 主规格

- **WHEN** PC 撤销该设备或设备授权到期
- **THEN** 聊天内容退出并显示重新扫码入口；若旧临时地址已经不可达，用户也能在连接失败页主动扫描新地址

### S-78e8baca07e1ead8.34a6669d36027a65 切换电脑

**记住入口并恢复聊天** · 主规格

- **WHEN** 已配对用户扫描另一台 PC 的有效配对码
- **THEN** 新电脑授权成功后，后续启动进入新电脑；若配对失败或用户取消，原电脑仍可打开

### S-2a161591d0839a47.4e5057b19a0d1007 从群文件预览返回

**复用 PC 移动界面与 Android 导航** · 主规格

- **WHEN** 用户在 APK 的群聊里打开已分享文件，然后连续使用系统返回
- **THEN** 先关闭预览并恢复原群聊，再返回会话列表；在根页面返回手机桌面后，再次启动仍可使用原配对

### S-b5fd94911c9b2ef6.819bddb586a7bc66 桌面与手机共用会话

**复用 PC 移动界面与 Android 导航** · 主规格

- **WHEN** 用户在手机创建单成员群并发送消息，随后在已有群聊中发言
- **THEN** 桌面显示两个群的对应消息，手机能看到 PC 返回的回复、工具记录和引用

### S-7b596c3e5d436cd1.b35cc60fcfb1a1ca 无效目标或跨域跳转

**配对链接与 WebView 权限边界** · 主规格

- **WHEN** 用户扫入非 HTTPS、本地文件、伪装的 cpolar 域名或证书无效的地址，或有效页面试图重定向至其它站点
- **THEN** 应用不向该目标发送配对凭据，不将该目标保存为电脑入口，用户仍可重新扫描

### S-b9d14512e9e84823.19603d62429a952e 保留可诊断信息

**配对链接与 WebView 权限边界** · 主规格

- **WHEN** 扫码后查看应用设置、可导出的日志或恢复活动所用的数据
- **THEN** 其中不含完整配对链接、一次性码或设备 Cookie；再次启动使用已保存的入口和 WebView 私有授权

### S-4ae14f5ba8d9b8ee.f618c63c57ffb3cb Audio and video chooser requests are accepted while arbitrary file types remain blocked

**Audio/video file picker support and WebView crash/recreation safety** · 主规格

- **WHEN** WebView triggers `onShowFileChooser` with `acceptTypes = ["video/mp4", ".mp4", ".wav", ".flac", ".mp3"]`
- **THEN** `ImageSelection` accepts the request as a media picker and validates returned `content://` URIs against supported audio/video MIME types
- **AND** requests with `["*/*"]` or `["image/*", "text/plain"]` remain rejected.

### S-02e8b21dd1a0c93c.d1270f5bc8b732db Crashed previousPage renderer is cleaned up cleanly

**Audio/video file picker support and WebView crash/recreation safety** · 主规格

- **WHEN** `onRenderProcessGone` fires for `previousPage` while switching computers
- **THEN** `MainActivity` destroys and clears `previousPage` without leaving a dead WebView reference or crashing on subsequent restore.
