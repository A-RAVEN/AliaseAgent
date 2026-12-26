# Android 验收模拟器恢复记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

12 月 12 日用户处理 Windows 弹窗后，5558 完成启动。测试员从 Android 最近任务重新打开 AliasAgent，原配对自动连接到同一隔离核心，列表重新显示「移动配对图片验收」。随后在手机移动访问面板成功生成一份新的两分钟邀请。这次恢复使用了原 AVD 的数据。[重启后读回的会话](android-5558-crash-restart-paired.png)

在独立 `rustmobile:5558` 的 19463 测试入口，已从安卓查看移动访问状态并实际撤销另一台 Windows 测试设备。被撤销设备收到 4003，安卓仍可正常返回列表。高级设置还确认了[相对客户端路径的拒绝提示](android-mobile-cpolar-relative-rejected.png)。编辑为合成绝对路径时模拟器进程退出，绝对路径尚未提交，预留名称、地区和路径的保存与重开也尚未验证。

Windows 的独立 Android Emulator 37.3.10 在 09:33:51（香港时间）记录宿主进程异常退出，退出事件为 `0xC0000005`。重启只使用原独立 AVD 数据、私有 DNS 和 CONNECT 代理。原参数、软件渲染、ANGLE 软件渲染以及关闭 Vulkan 且暂不接相机的宿主渲染路径均未恢复到 ADB 可用。随后把确属该独立二进制的窗口置前，看到标题为 **Android Emulator** 的崩溃报告隐私弹窗，正文为 “Android Emulator closed unexpectedly. Do you want to send a crash report about the problem?”。只有一份原事故报告，后续日志里复述的旧报告字段不代表新一次崩溃。代理及 19463 本机 TLS 监听仍可见。

恢复 5558 需要操作者本人处理此报告提示。窗口右下角的 **Don’t send** 可拒绝本次发送；未点击 **Send report**、**Don’t send** 或更改自动发送复选框。待原设备恢复可见后，先在同一工作区核对配对是否仍在；真实相机项目仍需要以原有图像输入配置启动 5558。M11、M12 与 N08 尚未实测。

另一个窗口 **Android Emulator - rustmobiledual:5572** 是独立双域 APK `com.aliasagent.mobile.acceptance.dual`。它停在 Android 相机权限提示，需要使用者本人为这份验收应用选择允许在使用应用时访问相机。该设备此前未扫描任何一台电脑，N04–N07 保持待验。[独立双域准备与验证](android-dual-origin.md)

后续由使用者处理了 Windows 弹窗，5558 恢复启动。以原数据、原私有代理和关闭相机的配置，通过系统最近任务打开验收应用，[原配对自动加载同一 19463 会话列表](android-5558-crash-restart-paired.png)。

5558 恢复后实际提交合成绝对路径得到[桌面信任内容不一致](android-mobile-cpolar-untrusted-rejected.png)。桌面先通过正常流程保存安全合成文件后，手机成功保存同内容的独立副本并跨端读回。接续的另一同签测试 APK 构建使用了不同的测试 CA，严格校验[拒绝原测试入口](android-upgraded-apk-prior-issuer-rejected.png)，采用正确夹具 CA 的同签构建原地覆盖后，[未重新扫码即可进入原 19463 列表](android-corrected-ca-retains-pairing.png)。原授权、严格证书验证和系统信任均保留。

以活动夹具的 CA 重建同签验收包并原位升级后，[原配对恢复](android-corrected-ca-retains-pairing.png)。随后使用手机撤销自身设备，原生界面[要求重新配对](android-mobile-self-revoke-repair-required.png)，同时在[原电脑的列表](desktop-self-revoked-device-absent.jpg)核对该设备已经移除。
