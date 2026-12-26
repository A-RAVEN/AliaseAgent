# Android 打开配对链接

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

在 5558 的移动访问面板生成有效邀请，连续两次用鼠标点击「打开配对链接」后仍停在原面板，系统浏览器没有启动。[修复前界面](android-mobile-pair-link-stayed.png)

Web 页面原先对邀请使用 `_blank`，而 Android 壳会拒绝新窗口。现在 Android 壳中的链接使用 `_self`，原生导航只把来自就绪页面、由用户直接点击且与当前电脑同源的有效邀请交给系统浏览器。浏览器使用自己的设备会话，原应用保留原 WebView 的配对。桌面网页仍使用新标签页。

Web 定向测试 16 项通过，Android 单测 7 项通过。第一次构建使用了本机旧 APK 中另一夹具的 CA，安装后未能连接当前验收入口。重建直接取活动 TLS 夹具的公有 `ca.crt`，其 DER SHA-256 为 `02e6f90afdb767e73bc77cc73b3dcf483299f6f353b1fcf99df9e4668febb9d4`。验证验收、普通 debug、release APK 中该证书的数量分别为 1、0、0。验收包保留原包名、版本号和签名证书。

重建的验收包 SHA-256 为 `488f2ab579449dc7ccbc14b054056612e0f8346adddb5abf0dd25ca439787683`，隔离 Web 产物入口为 `assets/index-CM7MIYQC.js`。系统浏览器交接、独立配对以及返回后原会话读回，分别以实操结果登记。

5558 在[已配对的测试工作区](android-19466-paired-workspace.png)内重新生成邀请，用鼠标点击[有效期内的链接](android-mobile-pair-link-fixed-before.png)，前台随即切到系统的 [WebView Browser Tester](android-mobile-pair-link-external-browser.png)。其页面为空白。该浏览器进程在 11:15:42 记录 Chromium 网络错误 `-202`，独立测试 CA 仅打包进验收应用。[桌面的已配对设备列表](desktop-system-browser-handoff-device-list.jpg)仍只有原 Android 应用。此次已验证浏览器交接，浏览器独立完成配对尚无成功记录。

通过系统返回键[回到原应用](android-mobile-pair-link-return.png)，原授权仍可使用。随后在同一面板上点「管理 cpolar 预留域名」也[打开独立浏览器](android-mobile-reservation-external-browser.png)。隔离 DNS 无法解析该公共域名，浏览器显示 `net::ERR_NAME_NOT_RESOLVED`；[返回原面板](android-mobile-reservation-back.png)正常。
