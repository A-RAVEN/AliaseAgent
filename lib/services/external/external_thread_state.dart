// 外部 harness 的线程状态（change `add-external-harness-agent` D8 / 任务 2.3）。
//
// 两份仓储（`SessionRepository` / `GroupMemberRepository`）都使用同一个写入口语义：
// 原地写 `external_thread_id` + `external_last_seq`，并**核对恰好一行**被更新。
// 0 行（行不存在 / 已删除）或多行（主键重复）都必须显式失败 —— 静默 no-op 会让调用方
// 以为"水位已推进 / 状态已清空"，下一轮就会用错 thread。
class ExternalStateUpdateException implements Exception {
  const ExternalStateUpdateException({
    required this.table,
    required this.id,
    required this.updatedRows,
  });

  /// `sessions` 或 `group_members`。
  final String table;

  /// 目标行 id（会话 id 或成员 id）。
  final String id;

  /// 实际更新到的行数（期望恰好 1）。
  final int updatedRows;

  @override
  String toString() =>
      '外部线程状态没有更新到唯一既有行（$table，id "$id"，实际更新 $updatedRows 行，'
      '期望 1 行）：不会把失败当成成功，数据库保持原值。';
}
