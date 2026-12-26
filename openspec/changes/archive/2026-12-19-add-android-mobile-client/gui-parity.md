> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

> **2026-12-19 范围复核。** 区分 PC、模拟器和实体手机。真实断线及加人已有隔离模拟器证据，原生与实体设备缺口保留。 见[当前任务说明](tasks.md)。以下保留当时的记录。

# 桌面与 Android GUI 操作验收

后续在隔离核心用 AliasAgent CLI 发起已支持的操作，从同一数据根的实际界面读回并截图。保存类操作要重新打开界面读回。分别标明桌面 Web、Windows 原生壳、Android 模拟器及真机的运行范围。缺少 CLI 入口的检查点单列覆盖缺口，协议或组件结果单独记载。以下状态和截图记录已取得的历史观测。

## 2026-12-17 增量取证

使用同一数据根 `%TEMP%/aliasagent-uxcreation/aliasagent-test-work` 的 Windows 窗口与已授权 Android 模拟器，先退出上一实例才接替。下表补充旧清单，不把历史截图或同一次操作重复计入当日统计。

| 原编号 | 可复核的结果 | 证据和边界 |
| --- | --- | --- |
| L07、L11、N07 | 已有设备无需扫码即可续期，电脑退出后重新启动隔离核心，手机读回同一群和两名成员 | [启动、角色、请求、实际画面及清理](../2026-12-17-clarify-mobile-pairing-recovery/verification.md)。未切后台或锁屏，未验证断线瞬间的发件数 |
| M01、M07–09 | Windows 显示入口关闭。Android 显示当前电脑、1 台设备、邀请和换机入口。CLI 连续采样核对到期和再生成 | [两端截图](../2026-12-17-clarify-mobile-pairing-recovery/verification.md#同一数据根两个前台)和[脱敏采样](../2026-12-17-clarify-mobile-pairing-recovery/evidence/mobile-checks.jsonl)。CLI 不会使真实面板显示邀请内容，码图仍待验 |
| S01–05、G01–06 | 新建单人群替代旧单聊，建群必须有群主。多人创建、改名、邀请和删除有 CLI 及两端读回 | [当前操作定义](../2026-12-17-simplify-session-and-template-creation/verification.md#建群场景)与[两端原图](../2026-12-17-simplify-session-and-template-creation/verification.md#真实应用)。不把历史空群和配置新建表单作为现行目标 |
| N01–06、N08、M10–11 | 已核对当前电脑入口和键盘可用高度 | [键盘与换机](../2026-12-17-simplify-session-and-template-creation/verification.md#键盘与换机)。目前只有一个配对，未撤销它。扫码、切换两台电脑、系统权限以及真实公网断开仍待验 |

## 验收进度

截至 2026-12-09，按每端状态列分别统计。桌面列注明 Windows 原生壳或桌面 Web 的实测范围。

| 平台 | 通过 | 部分 | 待验 | 当前不可用 | 不适用 | 合计 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 桌面 | 13 | 16 | 129 | 0 | 4 | 162 |
| Android | 41 | 33 | 85 | 0 | 3 | 162 |

## 窗口、布局与连接

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| L01 | 打开应用窗口 | 核对桌面客户端启动、应用页加载与连接标志；Android 对照首次打开或重进。 | 通过（Windows 原生壳）；桌面 Web 已连接 | 通过（模拟器） | [Windows 原生连接](evidence/mouse/win-maximized.png) · [桌面 Web 连接](evidence/mouse/pc-web-home.png) · [Android 启动](evidence/mouse/native-launch.png) · [Android 会话列表](evidence/mouse/android-scan-result.png) |
| L02 | 改变窗口尺寸 | 由双栏缩至窄栏再恢复，检查已选会话与当前面板。 | 通过（Windows 原生壳由宽变窄再恢复，始终选中 Hi 群，恢复宽屏后显示成员面板） | 待验 | [Windows 窄屏 Hi 群](evidence/mouse/win-narrow-selected.png) · [Windows 恢复宽屏与成员面板](evidence/mouse/win-wide-selected.png) |
| L03 | 调整会话侧栏宽度 | 宽屏拖动分隔条；窄屏验证对应的独立列表入口和返回。 | 部分（Windows 宽屏拖动左分隔条后侧栏变宽；Windows 窄窗列表往返待验） | 通过（窄屏在独立列表与所选会话之间往返） | [Windows 拖宽左侧栏](evidence/mouse/win-left-sidebar-after-drag.png) · [Android 选中单聊](evidence/mouse/android-single-selected.png) · [Android 返回独立会话列表](evidence/mouse/android-single-back.png) |
| L04 | 调整成员面板宽度 | 宽屏拖动成员分隔条；窄屏打开成员全页并返回。 | 部分（Windows 宽屏拖动右分隔条后成员面板变宽；Windows 窄窗成员页往返待验） | 通过（窄屏打开成员页并返回群详情、群聊） | [Windows 拖宽成员面板](evidence/mouse/win-members-wider.png) · [Android 成员页](evidence/mouse/android-member-second-view.png) · [Android 返回群详情](evidence/mouse/android-member-back-details.png) · [Android 返回群聊](evidence/mouse/android-group-return-from-members.png) |
| L05 | 最小化和还原应用 | 从桌面任务栏或 Android 最近任务切回，检查会话内容与草稿。 | 待验 | 待验 | 待验 |
| L06 | 最大化和恢复桌面窗口 | 用系统窗口控件切换；Android 验证旋转或可用分屏下完整显示。 | 通过（Windows 原生窗口通过系统控件最大化和恢复，Hi 群选中状态保留） | 待验 | [Windows 原生最大化](evidence/mouse/win-maximized.png) · [Windows 恢复窄窗口](evidence/mouse/win-narrow-selected.png) · [Windows 恢复宽窗口](evidence/mouse/win-wide-selected.png) |
| L07 | 关闭和重开客户端 | 关闭窗口或退出 Android，重开后核对连接和会话。 | 待验 | 通过（模拟器冷启动后保留会话） | [Android 冷启动](evidence/mouse/android-cold-launch.png) · [Android 重连后的会话](evidence/mouse/android-cold-reconnected.png) |
| L08 | 从会话返回列表 | 选一个会话，用屏内返回或相应桌面列表交互，检查选中状态。 | 待验 | 通过（模拟器单聊返回列表） | [Android 单聊返回](evidence/mouse/android-single-back.png) |
| L09 | 用系统返回退出最上层界面 | 连续返回弹窗、子页和会话；检查每次仅退出一层。 | 待验 | 通过（图片弹窗、模板表单、成员及上下文各返回一层，根页可退出） | [Android 图片预览返回会话](evidence/mouse/android-image-preview-return.png) · [Android 模板表单返回列表](evidence/mouse/android-template-back-fixed.png) · [Android 上下文返回](evidence/mouse/android-context-return.png) · [Android 成员页系统返回](evidence/mouse/android-member-back.png) · [Android 根页系统返回](evidence/mouse/android-system-back-exit.png) |
| L10 | 键盘展开时操作底部按钮 | 输入长草稿并滚动至保存或发送按钮，验证键盘收起后状态。 | 待验 | 部分（修复后在软键盘展开时可展开提示、发送短草稿并收到回复；长草稿及滚动到底部待验） | [Android 修复后键盘与提示](evidence/mouse/android-keyboard-prompt-fixed.png) · [Android 成功发送并回复](evidence/mouse/android-keyboard-send-fixed.png) · [Android 修复前遮挡对照](evidence/mouse/android-keyboard-prompt-overlap.png) |
| L11 | 切后台后恢复连接 | 短暂无网后继续，检查状态与最新聊天，正在发送仅完成一次。 | 待验 | 部分（核心终止并恢复后，沿用原配对重新显示会话列表；后台切换及中断时发送只完成一次待验） | [Windows 核心中断的状态](evidence/mouse/win-core-disconnect.png) · [Android 核心恢复后返回会话列表](evidence/mouse/android-reconnected-list.png) |
| L12 | 从 Windows 托盘打开桌面窗口 | 从托盘打开窗口，核对桌面窗口可见。 | 待验 | 不适用（本阶段仅桌面操作） | 桌面待验 |
| L13 | 从 Windows 托盘退出应用 | 核对电脑上的应用及其拥有的核心和隧道是否退出。 | 待验 | 不适用（本阶段仅桌面操作） | 桌面待验 |
| L14 | 在核心退出后重新启动核心 | 用桌面壳重启核心，核对桌面恢复连接。 | 待验 | 不适用（本阶段仅桌面操作） | 桌面待验 |

## 首启向导

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| W01 | 首次配置启动本地 Codex | 用无配置测试核心；核对向导提示和创建的默认模板。 | 待验 | 待验 | 待验 |
| W02 | 首次配置连接 HTTP Provider | 填地址和密钥并连接；检查探测结果和模型目录。 | 待验 | 待验 | 待验 |
| W03 | 处理向导连接失败并重试 | 错误地址失败后修正；核对表单保留与重新探测成功。 | 待验 | 待验 | 待验 |
| W04 | 返回上一步修改配置 | 探测成功后返回，改连接参数重新探测。 | 待验 | 待验 | 待验 |
| W05 | 选择模型和输入模态并启动 | 完成向导；核对默认模板、模态与会话可发送。 | 待验 | 待验 | 待验 |
## 移动访问管理

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| M01 | 查看移动访问状态 | 读当前公网地址、隧道状态与设备列表，验证返回。 | 通过（Windows 原生壳和桌面 Web 均查看入口、隧道状态和设备列表，并关闭面板返回） | 通过（确认已就绪的入口地址、隧道状态和已配对设备，关闭面板回到列表） | [Windows 原生壳入口和设备](evidence/mouse/win-remote-ready.png) · [桌面 Web 状态与邀请区域](evidence/mouse/pc-pair-code-masked.png) · [桌面 Web 关闭面板](evidence/mouse/pc-close-access.png) · [Android 入口就绪与设备列表](evidence/mouse/android-access-online.png) · [Android 关闭面板返回列表](evidence/mouse/android-access-close.png) |
| M02 | 设置动态地址并开启 | 用授权测试隧道；子域名留空，核对地址与启用状态。 | 待验 | 待验 | 待验 |
| M03 | 设置预留域名与地区 | 填授权测试域名并选择地区，核对重读的配置。 | 待验 | 待验 | 待验 |
| M04 | 指定 cpolar 可执行文件 | 展开高级设置，用测试环境可执行文件路径，重读核对。 | 待验 | 部分（展开高级设置可见客户端路径输入及自动查找提示；填写、保存和重读待验） | [Android cpolar 高级设置](evidence/mouse/android-cpolar-advanced.png) |
| M05 | 打开 cpolar 预留域名管理 | 点击页内链接，核对浏览器目标与返回应用。 | 待验 | 通过（外部浏览器打开 dashboard.cpolar.com 登录页；修复后复测返回原移动访问面板，入口和设备正常显示） | [Android 修复后高级设置](evidence/mouse/android-access-advanced-fixed.png) · [Android 外部浏览器打开 cpolar](evidence/mouse/android-domain-manager-target.png) · [Android 修复后返回移动访问](evidence/mouse/android-access-return-fixed.png) |
| M06 | 修改活动隧道设置并重连 | 应用新设置，核对断连提示与新入口状态。 | 待验 | 部分（隔离环境留空应用入口设置，短暂断连后同一入口恢复就绪并保留设备；更换公网地址待验） | [Android 应用后短暂重连](evidence/mouse/android-access-apply-confirm.png) · [Android 同一隔离入口恢复](evidence/mouse/android-access-after-apply.png) |
| M07 | 生成配对二维码 | 核对二维码、可用链接和倒计时。 | 部分（桌面 Web 生成邀请，Android 真相机扫新码并完成配对；倒计时和直接打开邀请链接待验） | 待验 | [桌面 Web 生成邀请，二维码与链接区域已遮盖](evidence/mouse/pc-pair-code-masked.png) · [Android 扫码后连回](evidence/mouse/android-self-repaired.png) |
| M08 | 打开配对链接 | 用独立测试客户端打开，核对完成配对后的设备列表。 | 待验 | 待验 | 待验 |
| M09 | 二维码到期再生成 | 等待到期，核对旧二维码状态及新二维码可用性。 | 待验 | 待验 | 待验 |
| M10 | 撤销另一台设备 | 撤销测试设备，核对本机仍可用、目标设备断开。 | 待验 | 待验 | 待验 |
| M11 | 撤销当前设备并重新配对 | 核对当前授权失效，重新扫码后可连接。 | 待验 | 通过（撤销自己后原生界面要求重新配对，扫描桌面新码恢复原会话列表，设备代号变更） | [Android 撤销前的设备](evidence/mouse/android-before-revoke.png) · [Android 原授权失效](evidence/mouse/android-self-revoke-required.png) · [桌面 Web 生成新码，邀请区域已遮盖](evidence/mouse/pc-pair-code-masked.png) · [Android 重配后恢复会话](evidence/mouse/android-self-repaired.png) · [Android 新设备记录](evidence/mouse/android-new-device-visible.png) |
| M12 | 关闭远程访问 | 核对远程端断连和桌面状态，再由桌面恢复供后续试验。 | 通过（Windows 原生壳直接关闭隔离入口，手机显示断连，再由电脑恢复） | 通过（从手机关闭后观察断连，Windows 恢复同一隔离入口后，手机沿用旧授权自动恢复就绪） | [手机主动关闭后的恢复说明](evidence/mouse/android-remote-closed-guidance.png) · [Windows 直接关闭](evidence/mouse/win-direct-disabled.png) · [电脑关闭后的手机反馈](evidence/mouse/android-pc-turned-tunnel-off.png) · [Windows 再次开启](evidence/mouse/win-direct-reenabled.png) · [手机同一授权重连](evidence/mouse/android-remote-ready-fixed.png) · [先前的关闭状态](evidence/mouse/android-remote-disabled.png) · [Android 隧道关闭后无法连接](evidence/mouse/android-remote-offline.png) · [Windows 确认已关闭](evidence/mouse/win-remote-disabled.png) · [Windows 重新开启](evidence/mouse/win-remote-restored.png) · [Windows 隔离入口就绪](evidence/mouse/win-remote-ready.png) · [Android 旧授权自动恢复](evidence/mouse/android-remote-resumed.png) |
## Android 原生接入

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| N01 | 授权或拒绝相机权限 | 首次扫码拒绝后在系统设置恢复，重新打开扫描器。 | 不适用（Android 权限） | 部分（出现权限提示，授权后打开相机；拒绝后经设置恢复待验） | [Android 权限提示](evidence/mouse/native-camera-deny.png) · [Android 授权后进入相机](evidence/mouse/native-camera-grant.png) |
| N02 | 扫描有效配对码 | 用设备相机完成真实配对，核对打开正确电脑。 | 不适用（Android 扫码） | 通过（模拟器夹具） | [Android 配对后的目标会话列表](evidence/mouse/android-scan-result.png) |
| N03 | 扫描无效或过期二维码 | 核对可读错误和继续扫码入口。 | 不适用（Android 扫码） | 通过（无效格式二维码触发原生提示，返回后仍可通过换电脑扫码；过期码显示重新配对入口） | [Android 无效码原生提示](evidence/mouse/android-invalid-code-feedback.png) · [Android 过期码反馈](evidence/mouse/android-expired-qr.png) |
| N04 | 取消扫描 | 返回换机前的原电脑或首次接入界面。 | 待验 | 通过（已配对时在 D 会话点击换电脑，取消扫描后返回同一电脑及 D 会话） | [Android 从原会话打开相机](evidence/mouse/android-native-change-camera.png) · [Android 取消扫描返回 D](evidence/mouse/android-native-change-cancel.png) |
| N05 | 切换到另一台电脑 | 用第二测试入口，核对正确的会话和身份。 | 待验 | 待验 | 待验 |
| N06 | 换机失败后返回原电脑 | 错误测试入口触发失败，返回原连接。 | 待验 | 待验 | 待验 |
| N07 | 重新连接已配对电脑 | 重启应用或临时中断，核对无须重新配对。 | 待验 | 通过（模拟器冷启动沿用既有授权） | [Android 冷启动](evidence/mouse/android-cold-launch.png) · [Android 原授权重连](evidence/mouse/android-cold-reconnected.png) |
| N08 | 从接入失败页重试 | 目标入口恢复后重试，核对工作区成功显示。 | 不适用（Android 重试界面） | 部分（离线状态及重试操作；原授权恢复待验） | [Android 离线](evidence/mouse/native-home.png) · [Android 点击重试](evidence/mouse/native-retry.png) |
| N09 | 从文件选择取消返回 | 打开 Android 图片选择器再取消，核对草稿保留。 | 待验 | 通过（退出系统图片选择器后回到原单聊，草稿 D 保留） | [Android 打开系统选图](evidence/mouse/android-picker-cancel-start.png) · [Android 取消后保留草稿 D](evidence/mouse/android-picker-cancel-draft.png) |
| N10 | 从系统选图返回应用 | 测试图库选择图片，核对待发送预览。 | 待验 | 通过（模拟器固定测试图） | [Android 选图](evidence/mouse/android-single-pick.png) · [Android 待发附件](evidence/mouse/android-single-attachment.png) |
| N11 | 打开外部 HTTPS 链接 | 核对 Android 交给系统浏览器，返回后原会话可用。 | 待验 | 待验 | 待验 |
## Provider 配置

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| P01 | 打开并关闭 Provider 配置 | 从设置菜单进入，检查窄屏返回原处。 | 通过（Windows 原生壳打开配置后关闭，返回原单聊） | 通过（模拟器连接后进入并回到原会话列表） | [Windows 打开](evidence/mouse/win-provider-open.png) · [Windows 返回单聊](evidence/mouse/win-provider-closed.png) · [Android 已连接配置](evidence/mouse/android-provider-connected.png) · [Android 返回列表](evidence/mouse/android-provider-done.png) |
| P02 | 新建 HTTP Provider | 用隔离测试地址和虚拟密钥，保存并重读目录。 | 待验 | 待验 | 待验 |
| P03 | 编辑 HTTP Provider | 改地址，密钥留空，核对已存密钥仍可探测且表单不回显。 | 待验 | 通过（模拟器编辑后保存并探测到一条目录，重开确认保存的地址与空密钥框） | [Android 编辑表单](evidence/mouse/android-provider-edit.png) · [Android 保存后列表](evidence/mouse/android-provider-save.png) · [Android 重开核对](evidence/mouse/android-provider-edit-readback.png) |
| P04 | 重命名 Provider | 用被测试模板引用的 Provider，核对引用同步迁移。 | 待验 | 待验 | 待验 |
| P05 | 新建 Codex Provider | 选择本地执行方式，配置命令和超时并重读。 | 待验 | 待验 | 待验 |
| P06 | 编辑 Codex Provider | 改启动或关闭超时；核对字段保存，HTTP 字段切换正确。 | 待验 | 待验 | 待验 |
| P07 | 手动探测 Provider | 确认探测状态、模型目录与结果信息。 | 通过（Windows 原生壳点击探测后目录为一条，显示本次探测结果） | 通过（模拟器手动探测显示成功和目录数） | [Windows 探测结果](evidence/mouse/win-provider-action.png) · [Android 探测结果](evidence/mouse/android-provider-probed.png) |
| P08 | 修正 Provider 保存或探测错误 | 制造可恢复错误，修正后检查重新成功。 | 待验 | 部分（断线时可见错误，重连后可重新打开；保存错误和原草稿待验） | [Android 未连接提示](evidence/mouse/android-provider-current.png) · [Android 重连后](evidence/mouse/android-provider-after-reconnect.png) |
| P09 | 取消 Provider 修改 | 保留原配置，重开检查。 | 通过（Windows 原生壳追加 /v1 后取消，重开显示原地址） | 通过（模拟器软键盘追加 z 后取消，重开显示原地址） | [Windows 修改](evidence/mouse/win-provider-cancel-draft.png) · [Windows 重开](evidence/mouse/win-provider-cancel-readback.png) · [Android 修改](evidence/mouse/android-provider-cancel-draft.png) · [Android 重开](evidence/mouse/android-provider-cancel-readback.png) |
| P10 | 删除 Provider | 先验证被引用时的错误或限制，再删无引用测试项。 | 待验 | 待验 | 待验 |
| P11 | 设置全局图片模型 | 展开全局工具设置，选目录模型并保存重读。 | 待验 | 待验 | 待验 |
| P12 | 录入全局自定义图片模型 | 手填测试模型，核对来源和当前值。 | 待验 | 部分（手填保存后出现当前值；重开读回待验） | [Android 手填模型保存](evidence/mouse/android-image-default-saved.png) |
| P13 | 清除全局图片模型默认值 | 保存继承或空配置，重新打开核对。 | 待验 | 部分（保存清空后显示尚未设置；重开读回待验） | [Android 全局默认值清空](evidence/mouse/android-image-default-cleared.png) |
## Agent 模板与工具

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| T01 | 打开并关闭模板配置 | 从设置菜单进入，核对回退位置与按钮可滚到。 | 待验 | 部分（已打开配置，系统返回表单上一层且可关闭；滚至全部按钮待验） | [Android 模板表单](evidence/mouse/android-template-layout-fixed.png) · [Android 返回模板列表](evidence/mouse/android-template-back-fixed.png) · [Android 关闭模板配置](evidence/mouse/android-template-close.png) |
| T02 | 创建 HTTP 模板 | 配置 Provider、模型、思考档、上下文、正文和模态并重读。 | 待验 | 待验 | 待验 |
| T03 | 创建 Codex 模板 | 选本地 Provider、模型和档位，检查目录不可用时的手填入口。 | 待验 | 待验 | 待验 |
| T04 | 编辑模板基础参数 | 编辑系统提示、窗口或压缩阈值，核对已保存值。 | 待验 | 待验 | 待验 |
| T05 | 修改输入模态 | 添加及撤回图片模态，核对会话中的选图可用性。 | 待验 | 待验 | 待验 |
| T06 | 上传模板头像 | 选择图片并保存，检查列表及新会话显示。 | 待验 | 待验 | 待验 |
| T07 | 清除模板头像 | 重开编辑核对已清除并恢复身份图案。 | 待验 | 待验 | 待验 |
| T08 | 搜索与筛选工具 | 按名称和用途查找，展开分类并检查匹配项。 | 待验 | 待验 | 待验 |
| T09 | 单选和移除工具 | 选工具后从已选区移除，保存重开核对。 | 待验 | 待验 | 待验 |
| T10 | 批量选择与取消工具 | 含混合选择和筛选时，检查未匹配工具的状态。 | 待验 | 待验 | 待验 |
| T11 | 保存空工具配置 | 清空已选并保存，重新打开应显示空。 | 待验 | 待验 | 待验 |
| T12 | 配置模板图片生成模型 | 开启图片工具后选目录或自定义值，验证覆盖及恢复继承。 | 待验 | 待验 | 待验 |
| T13 | 从已有模板派生 | 核对自由正文、工具和固定素材引用，另存测试模板。 | 待验 | 待验 | 待验 |
| T14 | 取消模板编辑或派生 | 改过表单后取消，重读确认没有创建或修改。 | 待验 | 待验 | 待验 |
| T15 | 处理模板保存失败 | 用可恢复无效字段触发错误，修正后保存成功。 | 待验 | 待验 | 待验 |
| T16 | 删除模板 | 核对有引用时的反馈，删除无引用测试模板并重读。 | 待验 | 待验 | 待验 |
## 场景素材、版本与组合

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| R01 | 进入场景素材库并返回模板 | 检查关闭与系统返回均回到模板配置。 | 待验 | 部分（打开素材库并用关闭返回模板；系统返回待验） | [Android 场景素材库](evidence/mouse/android-scene-library.png) · [Android 关闭素材库](evidence/mouse/android-library-close.png) |
| R02 | 创建与切换场景 | 建立隔离测试场景，切到共享库再切回。 | 待验 | 部分（创建测试场景并切至共享库；切回原场景待验） | [Android 创建测试场景](evidence/mouse/android-scene-created.png) · [Android 共享库](evidence/mouse/android-shared-role-list.png) |
| R03 | 搜索场景素材 | 检索命中，无结果时改关键词恢复。 | 待验 | 待验 | 待验 |
| R04 | 新建角色卡 | 填正文、标签、职责、交付、能力，保存后读回。 | 待验 | 部分（创建角色卡并读回正文与用途；标签、职责、交付和能力字段待核对） | [Android 已保存角色卡](evidence/mouse/android-role-saved.png) |
| R05 | 新建提示词片段 | 选片段类型，保存并查看完整正文。 | 待验 | 待验 | 待验 |
| R06 | 修订已有素材 | 创建新版本并查看正文，核对旧版本仍可按版本读取。 | 待验 | 待验 | 待验 |
| R07 | 发布素材到共享库 | 从测试场景发布，切到共享库检索并打开。 | 待验 | 部分（发布后切到共享库找到并打开角色；关键词检索待验） | [Android 发布角色](evidence/mouse/android-role-shared.png) · [Android 共享库读回角色正文](evidence/mouse/android-shared-role-read.png) |
| R08 | 归档素材 | 归档测试条目，检查列表与按版本引用的行为。 | 待验 | 待验 | 待验 |
| R09 | 取消素材编辑 | 退出新增或修订，重读原内容。 | 待验 | 待验 | 待验 |
| R10 | 绑定模板角色卡与片段 | 选择场景、读取指定版本并分别加入，保存后读回。 | 待验 | 待验 | 待验 |
| R11 | 重新排列绑定片段 | 上移和下移相邻片段，核对组合正文顺序。 | 待验 | 待验 | 待验 |
| R12 | 解除素材绑定 | 移除角色卡和片段，保存后复读。 | 待验 | 待验 | 待验 |
| R13 | 处理素材写入失败及恢复 | 用验证错误触发失败，保留编辑正文并重试。 | 待验 | 通过（用途留空时提示校验错误并保留正文，补填后成功保存） | [Android 校验错误和保留正文](evidence/mouse/android-role-validation.png) · [Android 修正后保存](evidence/mouse/android-role-saved.png) |
## 用户身份

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| A01 | 修改用户头像 | 选择一张测试图片并保存，核对会话和侧栏头像。 | 待验 | 通过（模拟器选图后核对列表与既有消息头像） | [Android 用户头像](evidence/mouse/android-avatar-selected.png) · [Android 气泡头像](evidence/mouse/android-avatar-message.png) |
| A02 | 恢复用户默认头像 | 清除上传，核对侧栏与气泡恢复身份图案。 | 待验 | 通过（模拟器列表和气泡恢复默认） | [Android 用户头像恢复](evidence/mouse/android-avatar-reset.png) · [Android 气泡头像恢复](evidence/mouse/android-avatar-reset-message.png) |
| A03 | 处理头像失败状态 | 使用无效文件或临时故障，检查错误消息与重试。 | 待验 | 待验 | 待验 |
## 单聊

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| S01 | 新建普通单聊 | 核对会话列表出现新单聊及输入区可用。 | 通过（桌面 Web 与 Windows 原生壳均创建单聊，会话和输入区可见） | 通过（模拟器） | [桌面 Web 新单聊](evidence/mouse/pc-new-single.png) · [Windows 原生壳新单聊](evidence/mouse/win-new-single.png) · [Android 新单聊](evidence/mouse/android-new-single.png) |
| S02 | 按配置新建单聊 | 选择 general，配置共用、专属和实例追加说明，核对保存的提示词。 | 部分（同步读回 Android 创建的会话及三段说明；Windows 本机配置创建待验） | 通过（选择 general，输入共用 S、专属 P、实例追加 I，创建后读回三段） | [Android 配置输入](evidence/mouse/android-configured-inputs.png) · [Android 创建后的新单聊](evidence/mouse/android-configured-created.png) · [Android 已保存提示词](evidence/mouse/android-configured-readback.png) · [Windows 同步读回三段说明](evidence/mouse/win-configured-readback.png) |
| S03 | 预览单聊提示词 | 展开组合正文，核对缺能力反馈且未创建会话。 | 待验 | 部分（在创建前展开并核对完整组合正文；缺能力反馈及预览前后会话列表对照待验） | [Android 创建前提示词预览](evidence/mouse/android-configured-preview.png) · [Android 完整组合正文](evidence/mouse/android-configured-full-prompt.png) |
| S04 | 取消配置新建 | 填写后取消，核对列表没有多出会话。 | 待验 | 待验 | 待验 |
| S05 | 处理会话创建错误 | 由测试核心模拟可恢复失败，核对错误、保留草稿与重试。 | 待验 | 待验 | 待验 |
| S06 | 切换会话并恢复草稿 | 两个会话各写不同草稿，切回核对对应内容。 | 待验 | 通过（两个单聊各自写入草稿 D 和 E，往返后分别读回原草稿） | [Android 第一会话恢复草稿](evidence/mouse/android-first-draft-readback.png) · [Android 第二会话恢复草稿](evidence/mouse/android-second-draft-readback.png) |
| S07 | 重命名单聊 | 保存测试名称并重新选中核对。 | 待验 | 部分（保存后列表显示新名称；重新选中并核对会话待验） | [Android 打开重命名](evidence/mouse/android-rename-open.png) · [Android 编辑名称](evidence/mouse/android-rename-input.png) · [Android 列表显示新名称](evidence/mouse/android-rename-saved.png) |
| S08 | 取消重命名 | 核对原名和选中位置。 | 待验 | 待验 | 待验 |
| S09 | 删除单聊 | 先取消一次，再确认并核对列表和空选中状态。 | 待验 | 部分（取消后列表保留，确认后移除；删除当前选中会话后的状态待验） | [Android 删除确认](evidence/mouse/android-delete-confirm.png) · [Android 取消仍保留](evidence/mouse/android-delete-canceled.png) · [Android 确认后移除](evidence/mouse/android-single-deleted.png) |
| S10 | 切换单聊模板 | 选择可用模板，核对页头、模型能力与工具变化。 | 待验 | 待验 | 待验 |
| S11 | 处理模板切换失败 | 测试不可用模板，核对错误及原模板保持。 | 待验 | 待验 | 待验 |
| S12 | 在单聊选择工作目录 | 从工作路径打开，逐层浏览并确认，重读核对。 | 待验 | 部分（打开并浏览单聊目录；确认保存与重开读回待验） | [Android 当前目录](evidence/mouse/android-single-folder-open.png) · [Android 浏览父目录](evidence/mouse/android-single-folder-breadcrumb.png) |
| S13 | 用目录选择器地址和面包屑导航 | 检查上一级、直接输入目标路径和 Windows 此电脑盘符。 | 待验 | 部分（实测通过面包屑返回父目录；地址输入和 Windows 盘符待验） | [Android 面包屑和父目录列表](evidence/mouse/android-single-folder-breadcrumb.png) |
| S14 | 处理工作目录错误 | 尝试无效路径，核对失败反馈，再选有效目录保存。 | 待验 | 待验 | 待验 |
| S15 | 取消工作目录选择 | 选择不同路径后取消，核对原路径未变。 | 待验 | 通过（从默认目录浏览至父目录，取消后会话仍显示默认目录） | [Android 浏览至不同目录](evidence/mouse/android-single-folder-breadcrumb.png) · [Android 取消并保留原设置](evidence/mouse/android-single-folder-cancel.png) |
| S16 | 发送文字 | 核对用户消息、发送进度、流式和最终回复各自显示。 | 部分（Windows 本机发送、等待生成与最终回复已验；中间流式增量待验） | 部分（用户消息、最终回复和完成状态已验；中间流式增量待验） | [Android 输入草稿](evidence/mouse/android-single-type.png) · [Android 最终回复](evidence/mouse/android-single-sent.png) · [Windows 本机输入](evidence/mouse/win-preview-draft.png) · [Windows 延迟回复进行中](evidence/mouse/win-delay-running.png) · [Windows 再发后的最终回复](evidence/mouse/win-after-stop-reply.png) |
| S17 | 输入换行和提交 | 测试多行文本及输入法确定候选，核对最终发送次数和正文。 | 部分（Windows 同步读回安卓消息的两行正文；本机输入法与发送待验） | 通过（软键盘换行并确认候选 Km 后提交一次，修复版同一条历史消息保留两行） | [Android 多行草稿](evidence/mouse/android-multiline-draft.png) · [Android 确认输入法候选](evidence/mouse/android-ime-confirmed.png) · [Android 旧版发送一次但显示折叠](evidence/mouse/android-multiline-sent.png) · [Android 修复后历史显示两行](evidence/mouse/android-multiline-fixed.png) · [Windows 同步读回两行历史](evidence/mouse/win-multiline-fixed.png) |
| S18 | 管理待发图片 | 选择测试图、取消选图、移除附件、再发送并检查落地缩略图。 | 部分（同步读回附件缩略图；桌面选图、移除和发送待验） | 通过（核对选图、待发预览、移除和取消选图保留草稿，发送后聊天保留附件缩略图） | [Android 选图](evidence/mouse/android-single-pick.png) · [Android 待发送](evidence/mouse/android-single-attachment.png) · [Android 移除后](evidence/mouse/android-single-attachment-removed.png) · [Android 取消选图后保留草稿](evidence/mouse/android-picker-cancel-draft.png) · [Android 会话缩略图](evidence/mouse/android-image-preview-return.png) · [Windows 同步缩略图](evidence/mouse/win-single-synced.png) |
| S19 | 使用不支持图片的模板 | 附图后验证提示与恢复途径。 | 部分（同步看到图片未发送提示；本机复现及换模板待验） | 部分（可见图片未发送提示、会话仍可操作；换支持图像模板重试待验） | [Android 图片模态提示](evidence/mouse/android-image-preview-return.png) · [Windows 同步图片模态提示](evidence/mouse/win-single-synced.png) |
| S20 | 重试发送失败 | 让隔离模型返回失败，再重试，核对草稿、附件和重复消息。 | 待验 | 待验 | 待验 |
| S21 | 从缺工具提示切换模板 | 用缺工具模板测试可见提示，切换后发送。 | 待验 | 待验 | 待验 |
| S22 | 从缺工具提示编辑模板 | 点击编辑入口修复工具配置，回到会话验证。 | 待验 | 待验 | 待验 |
| S23 | 停止单聊生成 | 用延迟响应，点击停止后核对状态与后续可发送。 | 通过（延迟回复期间点击停止，终态可见，之后再次发送并收到回复） | 待验 | [Windows 延迟生成中](evidence/mouse/win-delay-running.png) · [Windows 停止终态](evidence/mouse/win-delay-stopped.png) · [Windows 停止后再发送并收到回复](evidence/mouse/win-after-stop-reply.png) |
| S24 | 恢复停止请求失败 | 在测试核心制造错误，核对反馈并完成停止或恢复发送。 | 待验 | 待验 | 待验 |
| S25 | 翻阅历史与回到底部 | 加载更早消息并核对滚动位置，再用按钮回到底部。 | 待验 | 待验 | 待验 |
| S26 | 检查上下文用量 | 打开用量页或占用环，核对分段、合计和缺少拆分提示。 | 待验 | 部分（分段和合计可见；缺少拆分提示待验） | [Android 上下文用量](evidence/mouse/android-single-context.png) |
| S27 | 读取和复制真实上下文 | 触发有效快照，按需读取完整 JSON，粘贴验证。 | 待验 | 部分（JSON 已加载，系统剪贴板显示内容；独立粘贴核对待验） | [Android 完整 JSON](evidence/mouse/android-single-json-loaded.png) · [Android 系统剪贴板预览](evidence/mouse/android-context-copied.png) |
| S28 | 重试真实上下文读取 | 测试读取失败后恢复，核对最终正文。 | 待验 | 待验 | 待验 |
| S29 | 打开已保存的实例提示词 | 验证创建时固定的正文、素材版本和实例说明。 | 部分（打开同步会话并读回模板正文和三段实例说明；固定素材版本待验） | 部分（打开已保存提示词并核对模板正文和三段实例说明；固定素材版本待验） | [Android 已保存正文与实例说明](evidence/mouse/android-configured-readback.png) · [Windows 跨端读回正文与说明](evidence/mouse/win-configured-readback.png) |
| S30 | 检查技能加载失败提示 | 用隔离会话加载无效技能，核对名称和失败原因。 | 待验 | 待验 | 待验 |
## 群聊

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| G01 | 新建空群 | 检查群类型、空态与添加首位成员入口。 | 通过（桌面 Web 与 Windows 原生壳均创建空群，显示新增首位成员入口） | 通过（模拟器） | [桌面 Web 空群](evidence/mouse/pc-new-group.png) · [Windows 原生壳空群](evidence/mouse/win-created-empty-group.png) · [Android 空群](evidence/mouse/android-new-group.png) |
| G02 | 按配置新建群聊 | 填群公告，创建后在群详情核对。 | 待验 | 待验 | 待验 |
| G03 | 重命名群聊 | 保存测试名称并重开核对。 | 待验 | 待验 | 待验 |
| G04 | 删除群聊 | 验证取消保留，再确认，核对成员与群入口。 | 待验 | 待验 | 待验 |
| G05 | 打开成员名单并返回 | 测试空群及有成员群，核对控制与返回的会话位置。 | 部分（Windows 原生壳显示名单；往返待验） | 部分（有成员时打开；空群名单与返回待验） | [Windows 原生名单](evidence/mouse/win-maximized.png) · [Android 群详情](evidence/mouse/android-group-details.png) |
| G06 | 新增普通成员 | 选择模板与默认建议名，核对成员卡及可发言。 | 通过（Windows 原生壳在测试群按默认模板和名称新增首位成员，成员卡可见并完成发言） | 通过（模拟器，默认名称、成员加入并成功发言） | [Windows 新增首位成员表单](evidence/mouse/win-first-member-dialog.png) · [Windows 保存后成员卡](evidence/mouse/win-first-member-saved.png) · [Windows 成员公开回复](evidence/mouse/win-group-unaddressed-result.png) · [Android 添加表单](evidence/mouse/android-add-member-open.png) · [Android 成员发言](evidence/mouse/android-group-completed.png) |
| G07 | 新增带实例提示词的成员 | 配场景、角色、片段及专属说明，预览并保存，重开验证。 | 待验 | 待验 | 待验 |
| G08 | 取消新增成员 | 改过草稿后取消，核对数量和重新打开的初始状态。 | 待验 | 通过（将默认名称改为 A 后取消，群内仍为一人，重开恢复默认 general） | [Android 修改名称草稿](evidence/mouse/android-cancel-join-draft.png) · [Android 取消后人数](evidence/mouse/android-cancel-join-count.png) · [Android 重开恢复默认](evidence/mouse/android-cancel-join-reopen.png) |
| G09 | 从新增成员失败恢复 | 测试重复名或其他可恢复错误，修正后核对。 | 待验 | 通过（重复 general 被拒，改为 A 后加入，成员列表变为两人） | [Android 重名错误](evidence/mouse/android-join-duplicate.png) · [Android 改名后加入](evidence/mouse/android-join-duplicate-recovered.png) |
| G10 | 编辑成员模板 | 更换模板并保存，重新打开核对生效结果。 | 待验 | 待验 | 待验 |
| G11 | 编辑成员工具子集 | 勾选与取消覆盖项，保存后核对实际生效。 | 通过（增选 list_dir 并保存后，再取消勾选并保存，重开核对生效仅有 read_file） | 通过（手机保存后重开，生效仅含 read_file；Windows 保存两项后 Android 重开读回两项） | [Android 保存并读回单工具](evidence/mouse/android-member-saved-fixed.png) · [Windows 勾选 list_dir](evidence/mouse/win-member-tools-select.png) · [Windows 保存两个工具](evidence/mouse/win-member-tools-saved.png) · [Android 跨端读回两个工具](evidence/mouse/android-pc-tools-readback.png) · [Windows 取消勾选 list_dir](evidence/mouse/win-member-uncheck.png) · [Windows 取消勾选后保存](evidence/mouse/win-member-uncheck-saved.png) · [Windows 重开仅 read_file 生效](evidence/mouse/win-member-uncheck-readback.png) |
| G12 | 编辑成员提示词追加 | 保存后读回并检查上下文。 | 待验 | 部分（重开成员编辑显示已保存追加内容；真实上下文待验） | [Android 成员追加内容](evidence/mouse/android-member-saved-fixed.png) |
| G13 | 编辑成员思考强度 | 按模板目录选档位，保存并重读。 | 待验 | 待验 | 待验 |
| G14 | 移除成员 | 确认卡标记、旧记录可查、输入不再允许选该成员。 | 待验 | 通过（移除 A 后剩一位活动成员，发言人名单不含 A；冷启动后显示「已移除」，进入 A 仍可查看旧发言） | [Android 执行移除](evidence/mouse/android-remove-member-finished.png) · [Android 发言人名单](evidence/mouse/android-after-removal-speakers.png) · [Android 冷启动后移除徽标](evidence/mouse/android-removed-badge-fixed.png) · [Android 进入 A 查看旧发言](evidence/mouse/android-removed-history-fixed.png) |
| G15 | 设置和清除群主 | 用下拉或成员卡设为群主再清除，核对徽标与路由提示。 | 部分（Windows 原生壳清除并重新设为群主，选中值与徽标对应；本机触发群主路由提示待验） | 通过（确认设为群主和清除后的徽标变化，触发后可见群主路由「无人需要回应」） | [Windows 清除群主](evidence/mouse/win-owner-cleared.png) · [Windows 重新设为群主](evidence/mouse/win-owner-assigned.png) · [Android 群主已设置](evidence/mouse/android-admin-set.png) · [Android 已清除群主](evidence/mouse/android-admin-cleared.png) · [Android 群主路由结果](evidence/mouse/android-owner-route-result.png) |
| G16 | 配置群反应开关 | 启用及关闭，检查群事件和选中值。 | 待验 | 部分（开关可改，反应链事件待对照） | [Android 关闭自发反应](evidence/mouse/android-reactions-off.png) · [Android 恢复自发反应](evidence/mouse/android-reactions-on.png) |
| G17 | 配置群并行模式 | 更改并保存，刷新后核对状态。 | 待验 | 通过（并行开关双向变化，重开群详情读回已启用） | [Android 关闭并行](evidence/mouse/android-parallel-off.png) · [Android 开启并行](evidence/mouse/android-parallel-on.png) · [Android 重开设置读回](evidence/mouse/android-group-reopened-settings.png) |
| G18 | 设置或重置轮次上限 | 输入有效值并重读，用隔离对话触发轮次提示。 | 待验 | 待验 | 待验 |
| G19 | 编辑与清除群公告 | 保存正文，再清空保存，核对成员提示词使用新公告。 | 部分（同步看到手机保存的群公告；本机编辑与清空待验） | 部分（公告保存后重开读回，再清空保存；成员提示词应用待验） | [Android 公告保存后](evidence/mouse/android-announcement-saved.png) · [Android 重开读回公告](evidence/mouse/android-group-reopened-settings.png) · [Android 清空群公告](evidence/mouse/android-cleared-announcement.png) · [Windows 同步读回群公告](evidence/mouse/win-synced-group.png) |
| G20 | 取消公告编辑 | 改文案后退出，核对保存值不变。 | 待验 | 通过（将 Qa 改为 JQa 后取消，重开仍为 Qa） | [Android 公告改为 JQa 的草稿](evidence/mouse/android-announcement-changed-draft.png) · [Android 取消编辑](evidence/mouse/android-announcement-cancelled.png) · [Android 重开仍为 Qa](evidence/mouse/android-announcement-reopened-original.png) |
| G21 | 恢复公告写入失败 | 失败后核对旧公告与编辑草稿仍在，重新保存验证。 | 待验 | 待验 | 待验 |
| G22 | 选择和保存群工作目录 | 打开群目录选择器，浏览并保存，核对群详情和重开。 | 部分（Windows 原生壳同步读回；本地保存待验） | 通过（浏览、上一级、保存并重开读回） | [Android 目录选择](evidence/mouse/android-group-folder-open.png) · [Android 上一级](evidence/mouse/android-group-folder-up.png) · [Android 保存后](evidence/mouse/android-group-folder-saved.png) · [Android 重开读回目录](evidence/mouse/android-group-reopened-settings.png) · [Windows 原生同步工作路径](evidence/mouse/win-synced-group.png) |
| G23 | 取消或重试群工作目录保存 | 测试无效或不可访问路径，再选有效目录或取消。 | 待验 | 待验 | 待验 |
| G24 | 发送群消息由系统选择回复者 | 核对公开时间线、反应链与路由。 | 部分（Windows 留空发言人发送，默认成员在公开时间线回复；反应链与有群主时的路由明细待验） | 待验 | [Windows 未点名消息草稿](evidence/mouse/win-group-paste.png) · [Windows 默认成员的公开回复](evidence/mouse/win-group-unaddressed-result.png) |
| G25 | 指定成员发言 | 选择具体成员，核对回包和公开发言属于该成员。 | 待验 | 通过（分别点名 general 与 A，核对两人的公开回复各归所属成员） | [Android 点名 general](evidence/mouse/android-group-completed.png) · [Android 点名 A](evidence/mouse/android-second-speaker-result.png) |
| G26 | 取消群反应链 | 用延迟夹具取消，检查终态及链中群主编辑禁用。 | 待验 | 部分（取消终态已验；群主编辑禁用待验） | [Android 群反应链已取消](evidence/mouse/android-group-cancel.png) |
| G27 | 检查群反应链条件提示 | 分别观察强制发言、轮次上限、部分失败和链错误。 | 待验 | 待验 | 待验 |
| G28 | 翻阅群公开历史 | 向上加载更早消息，检查时间线、活动和滚动锚点。 | 待验 | 待验 | 待验 |
| G29 | 进入和切换成员视图 | 从头像、卡片或成员标签进入，再切成员和返回。 | 待验 | 通过（切换 A 和群主时分别显示各自记录，返回原成员、群详情和群聊） | [Android A 的成员视图](evidence/mouse/android-member-second-view.png) · [Android 切到群主](evidence/mouse/android-member-first-switch.png) · [Android 切回原成员](evidence/mouse/android-member-switch-back.png) · [Android 返回群详情](evidence/mouse/android-member-back-details.png) · [Android 返回群聊](evidence/mouse/android-group-return-from-members.png) |
| G30 | 读取成员上下文和私有记录 | 核对公开发言、私有行、已保存提示词及只有选定成员的过程。 | 待验 | 部分（公开发言和真实上下文已验；展开已保存的提示词显示当前实例没有提示词快照，有快照及私有记录隔离待验） | [Android 成员上下文和公开发言](evidence/mouse/android-member-context.png) · [Android 已保存提示词的无快照状态](evidence/mouse/android-member-saved-prompt.png) |
| G31 | 读取外部成员上下文状态 | 添加 Codex 成员，检查原生上下文说明和仍可查看的公开/私有活动。 | 待验 | 待验 | 待验 |
| G32 | 成员快照失败后重试 | 夹具制造快照错误，点重试并核对空态或有效快照。 | 待验 | 待验 | 待验 |
| G33 | 翻阅成员较早记录 | 加载更早记录后切换成员返回，核对各自位置。 | 待验 | 待验 | 待验 |
## 消息、文件和浏览器预览

| 编号 | 操作 | 前置条件与检查点 | 桌面 | Android | 截图 |
| --- | --- | --- | --- | --- | --- |
| V01 | 展开与收起思考和执行过程 | 测试已完成与流式过程，核对计数、工具参数与结果。 | 待验 | 待验 | 待验 |
| V02 | 检查命令执行状态和输出 | 覆盖进行中、成功、失败不同退出码以及可折叠详细输出。 | 待验 | 待验 | 待验 |
| V03 | 查看文件改动与差异 | 用测试夹具产生 diff，核对各段和省略提示。 | 待验 | 待验 | 待验 |
| V04 | 展开引用的文本和代码文件 | 找有行号链接的引用，核对高亮定位、滚动和回到会话。 | 部分（Windows 从回复链接打开并读取 Markdown；行号定位、滚动和关闭待验） | 部分（读到同一 Markdown 正文，关闭回原会话；行号定位和滚动待验） | [Windows 回复中的引用](evidence/mouse/win-preview-reply.png) · [Windows Markdown 预览](evidence/mouse/win-reference-preview.png) · [Android Markdown 预览](evidence/mouse/android-reference-preview.png) · [Android 关闭后返回原会话](evidence/mouse/android-reference-closed.png) |
| V05 | 打开 HTML 文件预览 | 核对渲染、返回和错误条件；用隔离测试文件。 | 待验 | 待验 | 待验 |
| V06 | 复制引用路径 | 分别测试可解析完整路径和不可解析原引用，并在外部粘贴核对。 | 待验 | 部分（展开并复制完整路径，系统剪贴板可见；不可解析引用和从外部粘贴待验） | [Android 展开文件路径](evidence/mouse/android-reference-path.png) · [Android 复制后的系统剪贴板](evidence/mouse/android-reference-copied.png) |
| V07 | 重试失败的文件预览 | 模拟文件不可读后恢复，保持同一引用。 | 待验 | 待验 | 待验 |
| V08 | 打开消息附件和生成图片 | 核对原始图片、关闭及缩略图，覆盖原生图与工具结果图。 | 部分（打开上传附件原图并关闭；生成图片和工具结果图待验） | 部分（打开上传附件原图并返回会话缩略图；生成图片和工具结果图待验） | [Windows 附件原图](evidence/mouse/win-image-preview.png) · [Windows 关闭附件原图](evidence/mouse/win-image-closed.png) · [Android 附件原图](evidence/mouse/android-image-preview-fixed.png) · [Android 返回会话缩略图](evidence/mouse/android-image-preview-return.png) |
| V09 | 检查附件丢失或读图失败 | 核对可读错误后仍可操作会话。 | 待验 | 待验 | 待验 |
| V10 | 看浏览器页面 | 有浏览器工具上下文时打开，核对地址、截图和继续刷新。 | 待验 | 待验 | 待验 |
| V11 | 处理浏览器预览暂无页面或故障 | 检查错误提示及恢复，关闭预览后回到对话。 | 待验 | 待验 | 待验 |
| V12 | 打开工具和聊天中的外链 | 核对真实浏览器目标及回到原消息。 | 待验 | 待验 | 待验 |
