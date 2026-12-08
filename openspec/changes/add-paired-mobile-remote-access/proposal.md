## Why

安卓浏览器已经可以操作 PC 上的 AliasAgent，但外出时缺少稳定且只对已授权手机开放的入口。本机试用 cpolar 时，网页能要求密码，匿名 WebSocket 却仍完成了握手；因此验收必须覆盖真实聊天通道。

## What Changes

- 在 Windows 桌面增加「移动访问」。用户显式开启 cpolar 远程访问，在电脑上显示短时一次性二维码，手机相机扫码后用现有浏览器进入会话。
- 支持账号已预留的 cpolar 固定二级域名，也支持临时地址试用。在固定地址上，已配对手机可以收藏网址，断网或重启后继续使用。
- 在 PC 上提供独立的移动访问网关，统一保护聊天页面、图片、文件预览和 WebSocket。桌面可查看、撤销已配对设备或关闭远程访问。

## Capabilities

### New Capabilities

- `mobile-remote-access` — cpolar 隧道、桌面控制、设备配对、远程请求授权与撤销。

### Modified Capabilities

- `mobile-web-chat` — 手机浏览器新增扫码进入、从书签恢复和区分网络中断与配对失效的体验。

## Impact

涉及 Windows 桌面控制入口、profile 私有状态、Dart 网关与核心协议边界、React 手机入口、Windows 发布目录及移动访问指南。复用 PC 的会话、工具执行与弱网回执机制。第一版面向手机浏览器和 Windows PC，使用已有 cpolar 客户端与账号；购买套餐、注册域名、原生 APK 和其它穿透服务均留在本次范围之外。
