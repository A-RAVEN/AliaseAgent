# Windows 原生验收壳目录操作

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

在隔离 test profile 的 `AliasAgent.QA.Navigation.exe` 上复核，PID 86564，窗口 55509284。原生窗口内的 WebView2 提供的地址为 `http://127.0.0.1:43709/`。该壳使用 原核心。首轮鼠标点单聊标题下的「切换」，实际打开「选择工作路径（单聊）」对话框。屏幕键盘遮挡时暂停，随后从同一对话框继续。[首轮原生窗口](native/S12-workspace-dialog-window-constrained.jpg)

| 项目 | 原生窗口实际结果 |
| --- | --- |
| S12 | 从单聊打开工作路径，跳转至 `paired-preview-workspace`，鼠标点「选择此目录」，标题立即显示新路径，重开选择器仍定位到同一路径。逐层从父目录点击子目录未实测。[保存后标题](native/S12-workspace-saved-header.jpg) · [重开读回](native/S12-workspace-reopened.jpg) |
| S13 | 点击面包屑「此电脑」读到 C:、D:、E:。从输入框直接跳转到目标，另点「上级」浏览父目录，两种导航均回显实际路径。[此电脑](native/S13-workspace-this-computer.jpg) · [直接跳转](native/S14-workspace-valid-recovery.jpg) · [上级目录](native/S15-workspace-parent-before-cancel.jpg) |
| S14 | 跳转合成不存在的路径，选择器保持打开并提示 `-32602`，说明找不到目录。改填有效绝对路径后错误消失，可以选择并保存。[错误](native/S14-workspace-invalid-error.jpg) · [恢复](native/S14-workspace-valid-recovery.jpg) · [保存后标题](native/S12-workspace-saved-header.jpg) |
| S15 | 重开已保存工作目录，鼠标点「上级」浏览有效父目录 `build`，点「取消」后返回单聊，标题仍显示原 `paired-preview-workspace`。[取消前](native/S15-workspace-parent-before-cancel.jpg) · [取消后](native/S15-workspace-cancel-preserved.jpg) |
| G22–G23 | 群资料目录选择及取消或恢复均待验。 |
| S04、S08 | 取消配置新建与取消重命名草稿未执行。 |

此轮未执行 IAB 跨端读回。此前浏览器中的目录证据仍保留在原验收矩阵。
