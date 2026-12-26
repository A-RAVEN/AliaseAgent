# 失败邀请的名单回归

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-17，先查[之前的成功邀请与两端证据](../2026-12-17-clarify-mobile-pairing-recovery/verification.md)。复用同一隔离数据根 %TEMP%/aliasagent-uxcreation/aliasagent-test-work，同一群 e98f1ba1-cdd0-4bde-802d-b1052921b53d。既有成功添加的成员未移除，也没有重做成功邀请。

## 结论

当前 Rust 在添加失败时没有新建成员行。调用链从 store/sessions.rs 的 group.member.add 进入 members::modify 事务。modify_in 先调用 prepare，templates::effective 先查目录再查模板窗口，两个都不可用即返回错误，尚未执行成员 INSERT。成员列表保留所有已移除记录。没有理由隐藏历史行或再增加一层校验。

新增 Rust 回归 missing_window_does_not_create_a_removed_member_or_reassign_history 通过。首次失败后完整名单在重启前后均只含群主。补上模板窗口后同名邀请成功。该成员正常移除后，再次使用无窗口的模板被拒，旧记录不变。仅补上目录窗口后可成功邀请同名新成员。重新打开后共有三行，原成员身份、移除时间和消息归属未变。

## 现场

所有产品操作经 CLI。测试窗口安装告警监听，使用已构建的 Rust debug，程序源码对应 b2a0405。本次仅增改规格、测试和验收证据。原始记录在本机 build/ux-recovery-1217/guard-results。

1. group.list 完整列举群主和连接检查员。通过 template.save 保存仅用于本试验的模板，沿用测试供应商 review 和 review-model，目录为空且未设 maxContextTokens。
2. group.member.add 邀请「试邀成员1217」，CLI 退出 4，错误 -32602「上下文窗口未知，请配置 max_context_tokens 或探测模型目录」。再次 group.list 返回的全部 ID、名字、模板、移除时间及配置版本与首次相同。workspace.show 定位后采集[桌面截图](evidence/pc-rejected.png)。template.delete 只清理刚创建的测试模板，全部回执留存。桌面壳正常退出，进程和端口释放后再切换 Android。
3. 在已配对的 Android 模拟器上复用原授权和同一根，使用 1.7.1-rc.1 验收包主机、同源 mobile-fixture 工作者及配对验收网页。扩展现有 roster 断言，核对 group.list 返回的原群主、两位在册成员 ID 和空的已移除 ID 列表，再通过 CLI 定位同一群。[Android 截图](evidence/android-rejected.png)仅证明可见内容。完整名单以 [CLI 记录](evidence/receipt.json)为准。

未回写旧库，也没有对早期 1C 遗留的单条记录猜测其来源。此处验证的是 Rust 版本对相同配置错误的行为。手机未另行发起邀请。
