import 'agent_runner.dart';

/// 运行中 Agent 实例的注册表：**按上下文句柄**管理实例。
///
/// 与 `AgentTypeRegistry`（模板定义）是两个不同对象：模板可以被反复修改、运行实例
/// 不能被当成模板；反过来，销毁一个实例也不许把它对应的模板删掉。
///
/// change `add-external-harness-agent` 任务 7.1：元素类型是 `AgentRunner` 接口，
/// 内置 `Agent` 与外部 `ExternalHarnessRunner` 都能登记。
class AgentRegistry {
  final Map<String, AgentRunner> _agents = <String, AgentRunner>{};

  /// 登记一个刚创建好的实例（同一句柄重复登记会覆盖，调用方应先 [lookup]）。
  void register(AgentRunner agent) {
    // 按**实例句柄**登记（agent-group-chat D3）：单会话 handle == sessionId（行为不变），
    // 成员实例则是 `<groupId>::<memberId>`，同一组 N 个成员互不覆盖。
    _agents[agent.handle] = agent;
  }

  AgentRunner? lookup(String handle) => _agents[handle];

  bool contains(String handle) => _agents.containsKey(handle);

  /// 当前运行的实例（只读快照）。
  List<AgentRunner> get instances =>
      List<AgentRunner>.unmodifiable(_agents.values);

  List<String> get handles => List<String>.unmodifiable(_agents.keys);

  /// 只从注册表移除，不销毁（销毁走 [disposeAndRemove]）。
  AgentRunner? remove(String handle) => _agents.remove(handle);

  /// 销毁并移除：先等整轮 Future 与后台压缩写库，再 `disposeContext`，最后释放实例。
  Future<void> disposeAndRemove(String handle) async {
    final agent = _agents.remove(handle);
    if (agent != null) await agent.dispose();
  }

  /// 销毁全部实例（应用关闭走这里）。
  ///
  /// 必须**先销毁、后清空**：父 Agent 的 `dispose` 要通过本注册表找到并取消它的
  /// 活动子 Agent；先清空注册表会让子运行既取消不到也清理不到（一次性子运行
  /// add-spawn-subagent-tool 5.2 实测）。
  Future<void> disposeAll() async {
    final agents = List<AgentRunner>.from(_agents.values);
    for (final agent in agents) {
      await agent.dispose();
    }
    _agents.clear();
  }

  void clear() => _agents.clear();
}
