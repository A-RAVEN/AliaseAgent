## Why

手机已经可以通过配对后的浏览器操作 PC 上的会话。用户希望从手机桌面启动一个独立应用，首次在应用内扫码，之后直接回到同一台电脑的聊天。

## What Changes

- 交付可侧载的 Android APK，内置二维码扫描和 WebView，加载 PC 提供的移动聊天界面。
- 首次扫码配对成功后记住入口。下次启动、解锁手机或 PC 重启时，使用同一固定地址和仍有效的设备授权恢复聊天。
- 在已配对的 Android App 和手机浏览器开放 PC 的应用内操作，包括 Provider、模板和工具、场景素材、单聊和群聊配置、用户头像、上下文及移动访问。已有有效授权随 PC 更新继续使用。
- 区分暂时离线、需要重新配对和主动切换电脑。扫描失败或取消时保留原来可用的连接。
- 用 AliasAgent CLI 发起已支持的应用操作，从相同数据根的实际界面读回并截图。扫码、系统返回等平台分支单列实际覆盖和缺少 CLI 入口的项目；保留会话同步、文件预览和重连的功能检查。

## Capabilities

### New Capabilities

- `android-mobile-client` 定义安卓应用的安装、扫码、连接恢复、WebView 导航和验收行为。

### Modified Capabilities

- `mobile-remote-access` 已配对设备可管理与 PC 相同的应用配置和移动访问入口，包括在更新前已配对的设备。

## Impact

新增独立 Android 构建工程与用户指南，复用 `mobile-web-chat` 和 `mobile-remote-access`。PC 继续负责模型、工具、文件工作目录、设备授权和隧道。APK 使用桌面生成的配对码，沿用现有用户账号与桌面流程。
