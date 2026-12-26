# Android 首启表单输入无响应

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

在已真实扫码的独立 Android 验收应用中，W03 先把测试网关指向错误地址，收到 HTTP 404。名称、地址和掩码密钥仍显示。随后编辑表单时 Android 弹出应用无响应对话框。

2026-12-12 08:47:09（香港时间），系统将此次 ANR 记在验收应用的 MainActivity。输入分发器等待一次键盘按下事件 5,002 ms。通过只读的 `dumpsys activity lastanr` 和 `dumpsys dropbox --print data_app_anr` 核对同一包的记录，摘出以下线程状态。

| 线程 | 系统采样时的调用 |
| --- | --- |
| main | `ViewRootImpl.draw` → `HardwareRenderer.setStopped` → `RenderProxy::setStopped` → `std::future<void>::get`，正在等待渲染线程完成操作。 |
| RenderThread | `ThreadBase::waitForWork` → `Looper::pollOnce` → `epoll_pwait`。 |

这次采样能定位等待发生在 Android 窗口绘制过程中，未能确定由哪一个操作触发。HTTP 返回 404 与系统输入超时分开记录。此处证据来自模拟器，归档仅保留与此次等待有关的状态。

从系统关闭应用、再从最近任务重开后，原配对仍然有效，首次配置向导的未提交字段已清空。重新填写正确的隔离网关地址和合成密钥后，手机读回 QA Chat Vision，并通过 Start 完成首次配置。[404 时字段仍在](android-wizard-wrong-address-404.png) · [系统无响应](android-wizard-android-unresponsive.png) · [重开后向导草稿已清空](android-wizard-reopened-after-anr.png) · [重新探测到模型](android-wizard-address-recovered-model.png)

## 源码复核

- 首启表单通过 WebSocket 异步调用 Windows 核心的 `provider.probeFetch`。核心请求网关并返回失败详情，表单保留 provider 名称、地址和密钥，只更新错误和忙碌状态。继续编辑地址只更新 React 状态，保存配置另由 Start 触发。手机端该链路没有同步联网或文件调用，也没有要求 Android 导航。记录中的 404 是网关探测结果，原生 HTTP 错误回调只对 WebView 主框架请求执行失败处理。[首启探测](../../../../../web/src/components/Wizard.tsx#L56) · [地址编辑](../../../../../web/src/components/Wizard.tsx#L185) · [WebSocket 请求](../../../../../web/src/protocol.ts#L400) · [核心探测](../../../../../lib/core/headless_core#L2112) · [主框架错误处理](../../../../../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L390)
- `MainActivity` 只在连接路径中创建 WebView，在替换连接、失败或销毁时释放。已连接时显示或隐藏键盘，窗口 inset 回调会改变根布局 padding 和顶部栏可见性，涉及窗口重排和重绘。此回调没有重建 WebView、显式等待或调用 `setStopped`。ANR 采样中的 `setStopped` 由 Android 的 `ViewRootImpl.draw` 进入。现有记录没有显示编辑过程中发生 WebView 重建或渲染进程退出。[键盘布局](../../../../../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L76) · [连接与创建](../../../../../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L231) · [渲染进程退出处理](../../../../../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L402)
- 源码中有一处独立的主线程同步调用。页面就绪回调调用 `CookieManager.flush()`，Android SDK 源码说明它阻塞调用者并可能执行 I/O。它属于连接就绪处理，404 后编辑地址的路径未调用它，现有 ANR 栈也未出现该调用。应用的 30 秒连接期限由 Handler 定时投递，就绪时取消，与系统报告的 5,002 ms 输入超时分别计时。[连接定时器](../../../../../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L335) · [就绪及 Cookie 持久化](../../../../../android/app/src/main/java/com/aliasagent/mobile/MainActivity.kt#L408)

可确认的故障是模拟器上主线程采样时在框架绘制路径等待，键盘事件未及时分发。单次采样中 RenderThread 处于轮询，无法还原此前的任务或唤醒顺序，也无法将超时归因于网关 404、应用的 Cookie 持久化、键盘重排或模拟器图形栈中的某一项。
