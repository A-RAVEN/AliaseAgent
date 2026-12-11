import 'scenario_prompt_service.dart';

/// Model-facing operations use the caller's bound scene and recipient.
/// Management RPCs have a separate, operator-facing interface.
const promptLookupTool = 'prompt_lookup';
const promptDraftTool = 'prompt_draft';

class PromptToolContext {
  PromptToolContext(this.sessionId, this.memberId, Iterable<String> allowed)
    : allowedTools = Set.unmodifiable(allowed);

  final String sessionId;
  final String? memberId;
  final Set<String> allowedTools;

  Future<Object?> call(String tool, Map<String, dynamic> input) async {
    if (!allowedTools.contains(tool)) {
      throw StateError('当前实例未获准使用此资料工具');
    }
    const library = ScenarioPromptService();
    final snapshot = await library.readSnapshot(sessionId, memberId: memberId);
    final sceneId = snapshot?['sceneId'];
    if (sceneId is! String) throw StateError('当前实例没有绑定场景组合');
    final actor = PromptActor(
      sceneId: sceneId,
      sessionId: sessionId,
      memberId: memberId,
      canWrite: tool == promptDraftTool,
    );
    void allowOnly(Set<String> keys) {
      if (input.keys.any((key) => !keys.contains(key))) {
        throw const FormatException('资料操作包含不支持的参数');
      }
    }

    if (tool == promptDraftTool) {
      allowOnly({
        'kind',
        'name',
        'summary',
        'body',
        'tags',
        'duties',
        'deliverables',
        'capabilities',
      });
      return library.save({...input, 'sceneId': actor.sceneId}, actor: actor);
    }
    switch (input['action']) {
      case 'search':
        allowOnly({'action', 'query'});
        return library.search({
          'sceneId': actor.sceneId,
          'query': input['query'] ?? '',
        }, actor: actor);
      case 'read':
        allowOnly({'action', 'id', 'revision'});
        return library.read({
          'sceneId': actor.sceneId,
          'id': input['id'],
          'revision': input['revision'],
        }, actor: actor);
      case 'preview':
        allowOnly({'action'});
        return library.preview({}, actor: actor);
      default:
        throw const FormatException('action 必须是 search、read 或 preview');
    }
  }
}
