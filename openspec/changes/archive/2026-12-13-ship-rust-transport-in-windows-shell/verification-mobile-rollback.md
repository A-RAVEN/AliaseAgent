# 同根移动设备回退的隔离对照

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

发布入口的固定地址选项只选择 cpolar 预留名称与地区。它仍要找到受信客户端及其账户文件，隧道回调也只接受 cpolar HTTPS 地址，随后通过普通系统信任验证公网 nonce。用本机合成 CA 与环回地址的实验须走已有的进程内测试接缝。本实验使用 test worker；原发布包的生产 cpolar 路径仍待验。

旧基线源码固定到 `f783056`。历史 runner 已支持从核心传入隧道工厂和健康验证器。构建脚本只在隔离源树导出这两项参数至旧入口与 runner，并为原健康 nonce 验证函数注入专用 CA 的 HttpClient。真实配对注册、cookie 响应、请求授权、SQLite 业务读回、设备存储和续期代码保持原修订。旧源至 1C 归档提交的 `lib/core/mobile_credentials` 无差异。

```powershell
./scripts/build_previous_mobile_rollback_fixture.ps1
./scripts/build_windows_core_kernel.ps1 -EntryPoint test/fixtures/mobile_transport_worker -OutputFile build/mobile-rollback-candidate-fixture.dill
node web/e2e/paired_mobile_persistence.mjs --previous-source-rollback "$CandidateRelease/core/aliasagent-core.exe" "$CandidateRelease/core/原虚拟机程序" build/mobile-rollback-candidate-fixture.dill "$PreviousRelease/core/原虚拟机程序" "$PreviousSourceFixture"
```

将 `$PreviousSourceFixture` 设为旧构建输出 JSON 中的 `kernel`。一次只运行一段核心。同一隔离根与测试 HTTPS 来源执行旧 旧核心 → 新 Rust 传输 + 现行 旧核心 业务 → 旧 旧核心。第一次用真实 `/pair/exchange` 获取专用设备授权，后两次先确认上代 session 的 WS 握手返回 401，再用原设备 cookie 调用真实 `/pair/renew`，断言响应 204 并通过新 WS 读回同一业务会话。检查每次收到新的 HTTPS 健康挑战、设备列表身份保持、持久文件没有原始 cookie 和旧进程退出。设备授权、邀请码及 session 值只在一次驱动生命周期内使用，报告仅保存制品哈希和各步状态。

持久设备保存在同根 `mobile-access/devices.json`，期限 90 天，续期要求有效的固定长度凭据、相同来源和摘要。30 分钟手机会话只保存在业务内存中，每次重绑定来源清空。Rust 传输阶段的升级 permit 也只归属当次监听及连接；客户端跨进程使用的是持久设备凭据，须重新续期。

该用例只证明前版基线源码与当前候选传输之间的移动兼容。正式 Windows 包的可运行性及同根会话回退仍以发布驱动证据为准。此文件只记录资产及执行方法，运行结果另记。
