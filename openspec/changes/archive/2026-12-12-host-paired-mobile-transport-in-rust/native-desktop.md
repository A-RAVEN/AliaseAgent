# 原生 Windows 桌面验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

本轮使用独立 Windows test profile、当前 Web 构建产物和环回模型夹具。实际窗口由 WinForms 壳和 WebView2 提供。该壳仍按 1C 的现有 旧核心 入口启动核心，Rust 主机与原生壳的集成留待 1D 验收。

原 57962 壳的 PID 26440 和 HWND 130030916 经 Windows 进程表核对。Computer Use 将其和另一个同名窗口归到同一旧发布路径，刷新后仍报告 `window id 130030916 no longer belongs to …; current owner is …`，其中两处路径相同。没有点击 57962 或其他同名窗口。后续分别使用唯一本地执行文件名的 52500 选择器壳和 55331 生命周期壳，两者都重新按独立 PID、HWND、可执行文件路径及环回监听核对。

## 实际界面结果

| 编号 | 结果 | 鼠标操作、观察及截图 |
| --- | --- | --- |
| L01 | 通过 | 独立原生壳启动，WebView2 打开应用会话页并显示「已连接」。[连接画面](evidence/native/L06-lifecycle-maximized.png) |
| L02 | 通过会话保留，子面板未验 | 宽窗点击新建会话，标题栏还原到窄窗时仍显示同一条 New Chat 与已连接标志，再最大化核对会话仍在。[宽窗选中](evidence/native/L02-selected-wide.png) · [窄窗](evidence/native/L06-restored.png) · [回到宽窗](evidence/native/L02-return-wide.png) |
| L05 | 待验 | 尚未从可唯一识别归属的任务栏入口做最小化和还原往返。 |
| L06 | 通过 | 通过原生标题栏鼠标点击最大化、还原及再次最大化，验证视口和会话。[最大化](evidence/native/L06-lifecycle-maximized.png) · [还原](evidence/native/L06-restored.png) |
| L07 | 部分 | 真实鼠标双击开发版产品快捷方式唤回原壳。关闭和会话读回仍待验。[固定开发版入口实测](#l07-固定开发版入口实测) |
| L08 | 部分 | 窄窗从 New Chat 点击「返回」，聊天页退回侧栏。视口过窄裁去完整列表，回到宽窗核对同一会话仍在。[返回后](evidence/native/L08-return-list.png) · [同一会话](evidence/native/L02-return-wide.png) |
| L09 | 部分 | 独立原生壳实际[进入配置新建的场景组合子面板和预览](evidence/native/L09-context-and-scene-open.jpg)，[收起子面板仍留在配置页](evidence/native/L09-config-after-subpanel-close.jpg)，再点取消[返回会话列表](evidence/native/L09-returned-session-list.jpg)。系统级返回和弹窗序列未验。 |
| L10 | 部分 | [Windows 屏幕键盘和长草稿](evidence/native/L10-keyboard-and-draft.jpg)同屏时实际[点击底部收起编辑器](evidence/native/L10-bottom-button-keyboard-visible.jpg)，随后点击发送并在[原会话看到合成正文](evidence/native/L10-send-with-keyboard.jpg)。未观察到屏幕键盘关闭后的草稿状态。 |
| L12 | 待验 | 未获得可明确归属此实例的托盘入口。 |
| L13 | 待验 | 未点击无法明确归属的系统托盘图标。 |
| L14 | 部分 | 核实 55331 的 原核心及 test 数据根后，用本机 CLI 让该核心退出。原生壳显示「核心已退出（退出码 0）」并指向托盘的「重启核心」。重启菜单未触发。[退出页](evidence/native/L14-core-stopped.png) |
| A01 | 部分 | 鼠标点「换头像」后，真实 Windows「打开」文件选择器出现。工具未能将它绑定为可操作窗。未选图和保存。 |
| A02 | 待验 | 没有成功上传的验收头像可用于恢复默认。 |
| A03 | 待验 | 没有通过系统文件选择器提交无效测试文件，因此没有头像失败结果。 |
| T05 | 待验 | 未核对修改模板输入模态后的选择器可用性。 |
| T06 | 待验 | 未完成模板头像上传和保存。 |
| T07 | 待验 | 未完成清除模板头像并重开核对。 |
| S18 | 待验 | 本轮未完成原生文件选择、取消、移除和发出后的缩略图往返。 |

## 可定位的工具阻碍与用户入口

**托盘。** 现有 WinForms 壳通过 `NotifyIcon.ContextMenuStrip` 渲染菜单。正常态提供「打开窗口」和「退出」，核心退出后追加「重启核心」。本轮 Computer Use 列表没有返回可与该 test 壳唯一对应的任务栏、托盘或已展开菜单目标。开启菜单前也无法验证其浮层能否被单独绑定。原生窗口处于最大化时，窗口截图没有展示托盘。没有对其他同名实例的图标发出输入。

再次运行同一 `--profile test --data-root <父目录>` 会分配新的测试子目录。源码按解析后的数据根生成单实例键，所以再次启动不会唤回原实例，也不能代记 L07 或 L12。相同数据根的既有进程可经单实例通知显示窗口，但当前隔离 test 入口没有重用本次根目录的命令。当前安全可行的真实用户入口仍是识别该隔离实例的托盘图标后使用菜单。

**系统文件选择器。** 52500 壳的截图包含 Win32「打开」对话框。Computer Use 的独立窗口列表未返回该对话框，截图中的地址栏由 `msedgewebview2.exe` 的 transient 所有。重观察后的第二次点击仍被拦截，反馈为 `point (563, 95) is over msedgewebview2.exe "地址: [已脱敏]", not target window AliasAgent.QA.Native.exe "AliasAgent"; activate the target or take a fresh screenshot before retrying`。保留选择器打开的观察，上传和取消仍待用能正确绑定该 transient 的方式或人工鼠标验证。对话框默认展示用户目录，未保存其截图。

实现入口见 [RuntimeProfile.cs](../../../../shell/AliasAgent.Desktop/RuntimeProfile.cs)、[Program.cs](../../../../shell/AliasAgent.Desktop/Program.cs)、[ShellApplication.cs](../../../../shell/AliasAgent.Desktop/ShellApplication.cs) 和 [LifecyclePolicies.cs](../../../../shell/AliasAgent.Desktop/LifecyclePolicies.cs)。

主线程也单独检查了 52500。将测试壳激活并点击「换头像」后，Computer Use 实际返回了宿主和「打开」选择器两个截图区域。用选择器自己的区域标识点击文件名输入框时，输入仍因目标是 msedgewebview2.exe 而被阻止。文件路径未写入，对话框也未提交。

为复核首启向导是否在真实 Windows 前台显示，另试过在独立临时配置的 Microsoft Edge 窗口打开本机测试首页。自动审批拒绝了这次启动，给出的原因为 `blocked by policy`。没有启动该窗口；原有网页截图仍按桌面 Web 证据登记。此尝试只针对环回 HTTP 向导，与 M08 的 HTTPS 配对验证各自记录。

## L07 固定开发版入口实测

按 [GUI 验收约定](../../../../Docs/TESTING.md#gui-功能的桌面与移动端验收)，在资源管理器用鼠标双击任务栏目录中原有的 `AliasAgent.lnk`。该快捷方式直接指向 `shell/dist/AliasAgent.Desktop.exe`，参数只有 `--profile dev`。原开发壳 PID 7608 的主窗口句柄从 0 变为 489426606。开发壳日志在 09:17:15.232 记录允许激活 PID 7608，在 09:17:15.438 记录窗口已从托盘显示并激活。环回端口 16706 仍由 PID 18224 监听。此步骤覆盖现行 WinForms 壳及 原核心的唤回路径。

Windows 进程表确认 489426606 属于上述开发壳。Computer Use 将同一句柄归入 `build/windows-release/AliasAgent-1.0.0-profile.3-win-x64/AliasAgent.Desktop.exe`，两次绑定都报告 `window id 489426606 no longer belongs to …; current owner is …`，其中两个所有者路径相同。没有点击窗口、执行最小化或保存会话画面。标题栏关闭、同一会话与连接状态读回仍待验。发布版、账号及配置未操作。

此前固定隔离目录的备用快捷方式依赖 PowerShell 来传入进程环境。Computer Use 禁止经资源管理器间接执行终端命令，因此没有点击该备用入口。

## L09 和 L10 原生补测

用独立 `AliasAgent.QA.Navigation.exe`（PID 86564、环回 43709）启动 test profile。鼠标完成首启向导，使用环回合成模型和同一空白验收会话。L09 在应用内逐层退回。L10 在[输入八行合成草稿后](evidence/native/L10-long-draft.jpg)打开 Windows 自带屏幕键盘，实际点击底部按钮发送。首次点击发送时窗口归属检查提示 WebView2，重新激活并重新观察，第二次点击成功。屏幕键盘标题栏关闭按钮两次点击后仍显示键盘，因此未登记关闭后的草稿读回。此处 WinForms 壳仍使用 原核心。七张 JPEG 完整解码通过，离线检查未检出二维码或疑似配对链接。
