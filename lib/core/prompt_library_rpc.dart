import '../services/scenario_prompt_service.dart';
import 'json_rpc.dart';

/// These handlers are only registered on the operator's management transport.
/// Model tool dispatch has its own narrower API and host-supplied identity.
class PromptLibraryRpc {
  static const library = ScenarioPromptService();

  String requiredString(Map<String, dynamic> args, String key) {
    final value = args[key];
    if (value is! String || value.trim().isEmpty) {
      throw FormatException('$key 必须是非空字符串');
    }
    return value;
  }

  JsonRpcMethod checked(JsonRpcMethod handler) => (args) async {
    try {
      return await handler(args);
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        e.message,
        data: {'reason': e.code},
      );
    } on FormatException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    } on ArgumentError catch (e) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        e.message.toString(),
      );
    } on StateError catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    }
  };

  late final JsonRpcMethod listScenes = checked(
    (_) async => {'scenes': await library.listScenes()},
  );
  late final JsonRpcMethod createScene = checked(
    (p) async => {
      'scene': await library.createScene(requiredString(p, 'name')),
    },
  );
  late final JsonRpcMethod search = checked(
    (p) async => {'items': await library.search(p)},
  );
  late final JsonRpcMethod read = checked((p) async {
    requiredString(p, 'sceneId');
    return {'item': await library.read(p)};
  });
  late final JsonRpcMethod save = checked(
    (p) async => {'item': await library.save(p)},
  );
  late final JsonRpcMethod archive = checked((p) async {
    requiredString(p, 'sceneId');
    await library.archive(p);
    return {'ok': true};
  });
  late final JsonRpcMethod publish = checked((p) async {
    requiredString(p, 'sceneId');
    return {'item': await library.publish(p)};
  });
  late final JsonRpcMethod preview = checked((p) async {
    final groupId = p['groupId'] == null ? null : requiredString(p, 'groupId');
    for (final field in [
      'commonNotes',
      'privateNotes',
      'systemPromptAppend',
      'systemPrompt',
      'sessionId',
      'memberId',
    ]) {
      if (p[field] != null && p[field] is! String) {
        throw FormatException('$field 必须是字符串');
      }
    }
    return library.preview({
      ...p,
      if (groupId != null) ...{
        'sessionId': groupId,
        'commonNotes': await library.commonNotesForMember(
          groupId,
          p['commonNotes'] as String?,
        ),
      },
    });
  });
  late final JsonRpcMethod snapshot = checked((p) async {
    final memberId = p.containsKey('memberId')
        ? requiredString(p, 'memberId')
        : null;
    return {
      'snapshot': await library.readSnapshot(
        requiredString(p, 'sessionId'),
        memberId: memberId,
      ),
    };
  });
}
