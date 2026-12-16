## Context

Windows 原生壳与已配对手机复用 `web/src/components/MobileAccess.tsx`。当前面板先列域名、客户端与启停按钮，再列生成二维码和设备。Android 的 `MainActivity.kt` 在聊天上方单设 44dp 的域名与「换电脑」栏。回归基线来自同一隔离核心上的 Windows 和 Android 15 模拟器。

| 检查点 | 已有证据 | 本次复测关注点 |
| --- | --- | --- |
| M01、M07、M09 | [Windows 就绪面板](../add-android-mobile-client/evidence/mouse/win-remote-ready.png)、[桌面 Web 已遮盖的邀请](../add-android-mobile-client/evidence/mouse/pc-pair-code-masked.png) | 优先操作的顺序、二维码过期与再生成。M09 双端待验 |
| N03、N04、N07 | [过期邀请](../add-android-mobile-client/evidence/mouse/android-expired-qr.png)、[取消换机回到 D](../add-android-mobile-client/evidence/mouse/android-native-change-cancel.png)、[原授权冷启动](../add-android-mobile-client/evidence/mouse/android-cold-reconnected.png) | 从连接状态换机、返回原会话及草稿。N05、N06 的当前版本交互待验 |
| M11、M12、L11 | [撤销后需重新配对](../add-android-mobile-client/evidence/mouse/android-self-revoke-required.png)、[电脑关闭入口后手机重试](../add-android-mobile-client/evidence/mouse/android-pc-turned-tunnel-off.png)、[手机主动关闭后提示](../add-android-mobile-client/evidence/mouse/android-remote-closed-guidance.png) | 从证据区分状态。隔离入口同址恢复已验，真实公网和真机锁屏重连待验 |

## Goals / Non-Goals

让用户在首次配对、日常重连和需要重新配对时，能找到适合当前状态的主操作。改动限于现有移动访问和原生接入流程。账号登录、新的全局设置、电脑进程管理及凭据协议不在范围内。

## Decisions

1. **就绪后先展示邀请与设备。** 延用现有状态查询与 `pair` 操作。有效入口就绪时，页面顺序为状态、连接手机、已配对设备、入口管理。高级区域集中动态或预留地址、地区、cpolar 客户端及关闭入口。生成邀请前校验当前授权与入口状态。已有邀请到期显示可重新生成的占位说明，换址或状态失效时收起旧码及链接。
2. **状态与快照分开。** 使用最近一次成功状态查询的本地时刻标注旧数据。`lastSeen` 表示设备最近使用时间，不能推导在线或撤销。首次读取保留加载态；已确认的空列表才显示「暂无设备」。恢复后用新响应统一替换地址、设备及操作按钮，并保留用户正在编辑的入口选项。
3. **在已有状态机上映射恢复动作。** 普通连接超时保留原地址，显示单一暂不可达提示，提供重试及主动扫描。收到本机关闭操作的受理结果时可指导从电脑重新开启。短会话过期先走原有续期；由可信网关确认设备授权失效后，才转入重新扫码。单次管理操作被拒只显示其错误。电脑可以报告当前有效入口变化；手机无法读取新入口时只说明如何从电脑核对。重连只恢复数据加载和订阅。
4. **正常换机收进连接状态。** 在已连接工作区提供一个小型、可命名和聚焦的连接状态入口，点击展示当前电脑与「换电脑」。在 APK 中由原生层处理扫码，关闭状态面板或取消扫描时回到原会话。若工作区用网页触发原生动作，仅允许已验证当前来源的主框架发出用户点击，拒绝子框架和外链。独立浏览器沿用自身配对入口。与[列表页脚](../archive/2026-12-17-simplify-session-and-template-creation/design.md)共用「当前电脑」入口。已连接时不再为域名和换机保留 44dp 原生栏，键盘收起也不恢复该栏，失败提示仍可见。
5. **独立归档。** 新增的 `mobile-connection-guidance` 仅定义呈现与恢复动作的优先级；服务端可以执行的操作仍由 `mobile-remote-access` 和现有权限决定。只有当前已授权且服务端允许的操作才进入面板。Android 活跃提案可单独归档。

6. **只提交实际改动。** 按[交互审阅](../../../Docs/interaction-review-2026-12-16.md)第 15、20 项，状态重试与配置提交分开。与最近有效配置比较规范化字段，未修改或改回原值隐藏应用，校验失败定位字段。外部配置变化时保留草稿并提示重新核对。应用会重连或关闭入口时，确认框说明当前入口、对设备的中断及邀请可能失效，取消不调用写方法。操作期间阻止双提交，结果未知先刷新核对，成功读回后再更新基准。

## Risks / Trade-offs

- 断网前轮询或用户操作的晚到结果可能覆盖新状态。沿用现有请求取消、防重入和活动入口校验，重新生成邀请后丢弃旧响应。
- 只有网络错误时无法知道电脑是否主动关闭或换了地址。把「到电脑查看移动访问」作为可选排查步骤，保留直接重试原址的路径。
- 折叠入口管理会多一次展开。保留明确的「入口管理」文字，展开后可读取并修改原配置；成功和失败都保留对应反馈。
