# Windows 兼容基线验收

2026-12-12 在 Windows x64 运行测试指南里的两个入口。源码与已安装的 1.1.0 发布目录分别启动独立进程。两次运行均通过启动身份检查与全部业务断言。报告移除了本机绝对路径，保留时间、构建身份与观察结果。[源码报告](source-result.json) · [发布目录报告](release-result.json)

- 单聊用环回模型产生可重复的文字、读文件、工具结果与继续发言。核对实时顺序、存储归属、重启后读回。
- 两次群派工分别路由给 Amber 和 Violet。两人实际读取自己的文件。换客户端、重发相同发送 ID、同根重启后分别查回原工具和交付，核对公开序号及交付份数。
- 群历史来自合成 SQLite 夹具。每个成员均有一次实际出站模型请求，成员视图与请求都保留本人身份和待办，排除他人私有标记与已折叠原文。初次播种的历史没有跨过保留近期原文的阈值，断言正确报出缺失待办；加长合成历史后复测通过。
- 错误目标单测确认只发了一次 `core.ping`。无效候选参数也返回失败。四个既有 Dart 压缩测试文件共 18 项通过。

```powershell
flutter test --no-pub --reporter expanded test/integration/group_compaction_test.dart test/integration/group_compaction_projection_test.dart test/integration/summary_integrity_test.dart test/unit/model_summary_provider_group_test.dart
```

### 真实网关复核

已运行的日常实例拒绝新连接。使用已安装的 1.1.0 发布程序、隔离配置与数据库副本，经 CLI 建立指定群主与审查员的普通网关群，两人均使用 `deepseek/deepseek-flash`。群号 `bebfe9e5-6d96-4791-b308-0322aa8470e5`，发送 ID `cfacf992-db5e-479c-abaa-15a592bf58ec`。群主派工、成员交付、群主结论的公开序号分别是 1176、1183、1187，CLI 返回完成。复核建议已用于补强断线重发去重与两次派工独立性断言。运行时另发现成员工具子集未被执行器完整落实，已登记到项目已知缺陷。
