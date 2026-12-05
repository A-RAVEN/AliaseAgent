import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/model_catalog_entry.dart';

/// `ModelCatalogEntry.defaultReasoningEffort`（change `add-external-harness-agent` 任务 1.2）。
///
/// Codex 的模型目录（`model/list` 的 `defaultReasoningEffort` / `models_cache.json` 的
/// `default_reasoning_level`）需要一个"默认档位"字段；magpie 的 `/v1/models` 没有这个键，
/// 读作未知、写回时整键省略。其余既有字段的解析/序列化口径逐字不变。
void main() {
  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  group('defaultReasoningEffort', () {
    test('Codex 默认档往返：snake_case 读、写回、再读回一致', () {
      final entry = ModelCatalogEntry.fromJson({
        'id': 'gpt-6.2-sol',
        'display_name': 'GPT 6.2 Sol',
        'default_reasoning_effort': 'high',
        'supported_reasoning_levels': [
          {'effort': 'low'},
          {'effort': 'high'},
        ],
      });
      obs('解析：id=${entry?.id} default=${entry?.defaultReasoningEffort} '
          '档位=${entry?.reasoningEfforts}');
      expect(entry, isNotNull);
      expect(entry!.defaultReasoningEffort, 'high');

      final json = entry.toJson();
      obs('toJson=$json');
      expect(json['default_reasoning_effort'], 'high');

      final round = ModelCatalogEntry.fromJson(json);
      expect(round!.defaultReasoningEffort, 'high');
    });

    test('也接受 camelCase 来源 defaultReasoningEffort（RPC Model 形状）', () {
      final entry = ModelCatalogEntry.fromJson({
        'id': 'gpt-rpc',
        'defaultReasoningEffort': 'max',
      });
      obs('camelCase 解析：default=${entry?.defaultReasoningEffort}');
      expect(entry!.defaultReasoningEffort, 'max');
      expect(entry.toJson()['default_reasoning_effort'], 'max');
    });

    test('snake_case 优先于 camelCase（同一对象两者都有时）', () {
      final entry = ModelCatalogEntry.fromJson({
        'id': 'both',
        'default_reasoning_effort': 'low',
        'defaultReasoningEffort': 'ultra',
      });
      obs('两者并存 ⇒ ${entry?.defaultReasoningEffort}');
      expect(entry!.defaultReasoningEffort, 'low');
    });

    test('magpie 目录没有该键：读作未知，toJson 不写回该键', () {
      final entry = ModelCatalogEntry.fromJson({
        'id': 'deepseek/deepseek-flash',
        'display_name': 'DeepSeek-V4.1-Flash',
        'context_window': 1048576,
        'supported_reasoning_levels': [
          {'effort': 'none'},
        ],
      });
      obs('无默认档：default=${entry?.defaultReasoningEffort} toJson=${entry?.toJson()}');
      expect(entry!.defaultReasoningEffort, isNull);
      expect(entry.toJson().containsKey('default_reasoning_effort'), isFalse,
          reason: '未知就整键省略（与 context_window / pricing 同口径）');
    });

    test('空串 / 非字符串 / null：读作未知，不写回', () {
      for (final raw in <Object?>[null, '', 42, {'x': 1}]) {
        final entry = ModelCatalogEntry.fromJson({
          'id': 'm',
          'default_reasoning_effort': raw,
        });
        obs('raw=$raw ⇒ default=${entry?.defaultReasoningEffort} '
            'hasKey=${entry?.toJson().containsKey('default_reasoning_effort')}');
        expect(entry!.defaultReasoningEffort, isNull);
        expect(entry.toJson().containsKey('default_reasoning_effort'), isFalse);
      }
    });

    test('既有字段与相等性/哈希不被新字段破坏', () {
      final a = ModelCatalogEntry(
        id: 'm',
        displayName: 'M',
        reasoningEfforts: const ['low', 'high'],
        defaultReasoningEffort: 'high',
      );
      final b = ModelCatalogEntry.fromJson(a.toJson());
      obs('往返相等：${a == b}；toString=${a.toString()}');
      expect(b, a);
      expect(b.hashCode, a.hashCode);
      expect(a.toString(), contains('defaultReasoningEffort=high'));
    });
  });
}
