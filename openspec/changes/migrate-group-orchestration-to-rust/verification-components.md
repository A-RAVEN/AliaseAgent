# 阶段 3 定向组件验收

命令从仓库根目录执行。以下只登记本轮实际运行的 Dart 组件检查。测试使用临时数据根和假模型侧车；未使用日常配置、正式候选进程或 GUI。

| 命令 | 实际结果 | 检查范围 |
| --- | --- | --- |
| `flutter test --reporter expanded test/unit/group_reaction_test.dart test/integration/group_reaction_scheduling_test.dart` | 67 项通过 | 结构化 `group_react`、点名解析与顺序、已移除成员过滤，以及无 Rust 宿主时既有调度、取消、收敛和公开消息可见性。这轮早于停放与恢复的收尾修订。|
| `flutter test --reporter expanded test/integration/group_publication_guard_test.dart` | 1 项通过 | 许可前拒绝不写入。许可后在事务中判失效，无公开行或任务证据，回报空序号。有效提交后读取同一原请求的公开序号和任务索引，证明 ACK 发生在两者入库之后。|
| `dart analyze lib/services/group_service.dart lib/services/message_repository.dart test/integration/group_publication_guard_test.dart` | 无问题 | 校验本轮 Dart 接线与回归测试的静态类型和 lint。|
| `git diff --check -- lib/services/group_service.dart lib/services/message_repository.dart test/integration/group_publication_guard_test.dart` | 退出 0 | 改动的空白检查。|

## 宿主边界源码复核

- Rust 以组 ID 和 epoch 锁定当前执行者。drop guard 回收被中止的运行，过期 epoch 不会释放新运行的锁定。可重试终态停放在有界表中，恢复需要匹配原 epoch，同组新运行会废弃旧停放项。Dart 只保留本进程内已有的 continuation，因此完整重启后只能读回持久证据。
- 使用完整派工租约校验提交、确认和结果。取消后拒绝新的许可；已经获许可的事务仍可回报真实序号或回滚，从而区分已经落盘的交付与晚到结果。未确认的许可不能完成该轮。上述是源码核对，正式候选异常路径需另行实跑。
- 代码审查发现三处异常边界。桌面截图脚本已在确认进程树归属后才请求关停，正常关停抛错也继续清理和检查监听。Dart 宿主控制的超时回调已处理取消帧写入失败。Dart 群服务已修正重试领取异常后仍显示旧动作的问题。旧动作失效时发送步骤更新，已结算且无保留纠正步骤的请求被移出调度缓存。该修订通过静态检查。

本记录不代替正式候选的两次重叠派工、旧 ID 回执、显式重试、同根重启和实际 GUI 截图。
