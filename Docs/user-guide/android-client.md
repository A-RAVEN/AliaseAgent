# 在安卓手机上使用 AliasAgent

Android 8.0 或以上的手机可以安装 AliasAgent APK。会话、模型、工具及工作目录都由 PC 管理。手机通过系统 WebView 显示 PC 的移动页面，请保持系统 WebView 为可用的更新版本。

## 安装并连接

1. 将开发构建产出的 `app-debug.apk` 传到手机，点击文件并按系统提示安装。从手机桌面打开 AliasAgent。
2. 在 PC 上运行含安卓客户端支持的 AliasAgent 版本，打开「移动访问」，启用入口，等到「公网入口已就绪」后点击「连接手机 · 生成二维码」。[PC 入口设置](mobile-web.md)
3. 在手机 App 中点「扫码连接电脑」，允许使用相机，扫描 PC 屏幕上的二维码。进入会话列表后就可以收发单聊和群聊消息。手机浏览器与 APK 各自配对，第一次使用 APK 要在 App 内扫一次。
4. 下次直接点手机桌面图标。使用同一固定地址并保留有效设备授权时，PC 应用重启也能重连。手机的系统返回键先关闭文件预览、弹窗或配置子页，再返回聊天、会话列表或手机桌面。

## 在手机上管理 PC 应用

会话列表中的「设置」提供 Provider、模板和场景素材配置，「配置新建」可以为单聊设置提示词或为群聊设置公告。在聊天中可以更改 PC 工作路径、查看成员设置、打开文件或浏览器预览，以及按需读取完整上下文。列表底部可以修改用户头像。「移动访问」可生成配对邀请、撤销设备、修改隧道设置和关闭远程访问。已有配对在 PC 更新后继续有效。[移动访问操作](mobile-web.md)

## 重试与换电脑

- 如果从手机点了「关闭远程访问」，请在电脑的「移动访问」中重新开启。原入口恢复且设备授权仍有效时，手机会自动重连。若电脑上的核心也已退出，需要先在电脑上启动 AliasAgent。
- 手机断网、PC 休眠或公网入口暂时不可用时，待连接恢复后点「重试连接」。
- 临时地址改变，或需要换一台电脑时，点「换电脑」或连接页的「扫码连接电脑」。新电脑配对成功后才会替换记住的入口。
- 遇到「需要重新配对」时，在目标 PC 生成新码。在 PC 的「移动访问」中撤销该设备后，它必须重新扫码才能再次使用。清除 App 数据或卸载重装也需要重新配对。
- 扫描时若曾永久拒绝相机权限，可从扫描提示进入 Android 应用设置，允许相机，再回到 App 扫描。

## 从仓库构建

在装有 JDK 17 或兼容 JDK、Android SDK Platform 36 和 Build Tools 的 PC 上，从仓库运行以下 PowerShell 命令。Gradle Wrapper 负责选择 Gradle 版本。

```powershell
cd android
.\gradlew.bat :app:testDebugUnitTest :app:assembleDebug
```

构建产物在 `android/app/build/outputs/apk/debug/app-debug.apk`，使用本机 Android 调试证书签名。若手机已安装同一签名的前一版，可覆盖安装并保留配对。普通扫码和安装可直接在手机上完成，USB 和 ADB 仅用于开发调试。

桌面和 Android 的逐项操作及当前验收进度见 [GUI 验收清单](../../openspec/changes/add-android-mobile-client/gui-parity.md)。配对客户端初版曾在 Android 15 x86_64 模拟器与 Windows 桌面上验证配对、会话同步、应用冷启动及设备撤销。[验收记录与截图](../../openspec/changes/add-android-mobile-client/acceptance.md)
