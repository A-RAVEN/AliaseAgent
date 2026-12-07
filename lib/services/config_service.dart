import 'dart:convert';
import 'dart:io';
import 'package:uuid/uuid.dart';

import '../models/app_config.dart';
import 'runtime_paths.dart';

enum ConfigStatus { ok, notFound, malformed }

class ConfigResult {
  final ConfigStatus status;
  final AppConfig? config;
  final String? error;

  const ConfigResult._({required this.status, this.config, this.error});

  factory ConfigResult.ok(AppConfig config) =>
      ConfigResult._(status: ConfigStatus.ok, config: config);

  factory ConfigResult.notFound() =>
      ConfigResult._(status: ConfigStatus.notFound);

  factory ConfigResult.malformed(String error) =>
      ConfigResult._(status: ConfigStatus.malformed, error: error);
}

class ConfigService {
  static String get homeDir => RuntimePaths.current.userHome;
  static String get workspaceDir => RuntimePaths.current.workspace;
  static String get configDir => RuntimePaths.current.dataRoot;
  static String get configPath => '$configDir${Platform.pathSeparator}config.json';

  /// 贴进输入区的图片落盘的位置（add-image-input）。
  ///
  /// 消息里**只记路径**，图片文件就放在这里。删除会话不会删这些文件 ——
  /// 记录里可能还引用着它们，清理规则见 `Docs/user-guide/chat.md` 的"限制"。
  static String get attachmentsDir =>
      '$configDir${Platform.pathSeparator}attachments';

  static ConfigResult load({String? configPath, RuntimePaths? runtime}) {
    final paths = runtime ?? RuntimePaths.current;
    final file = File(
      configPath ?? '${paths.dataRoot}${Platform.pathSeparator}config.json',
    );
    if (!file.existsSync()) return ConfigResult.notFound();

    final resolvedPath = file.path;
    try {
      final content = file.readAsStringSync();
      final json = jsonDecode(content) as Map<String, dynamic>;
      final providers = json['providers'];
      var migrated = false;
      if (providers is Map) {
        for (final item in providers.values.whereType<Map>()) {
          if (item['kind'] == null && item['provider_id'] == null) {
            item['provider_id'] = const Uuid().v4();
            migrated = true;
          }
        }
      }
      void migrateTarget(Object? value) {
        if (value is! Map || value.containsKey('provider_id') || providers is! Map) return;
        final provider = providers[value['provider']];
        if (provider is Map && provider['provider_id'] is String) {
          value['provider_id'] = provider['provider_id'];
          value.remove('provider');
          value.putIfAbsent('source', () => 'catalog');
          migrated = true;
        }
      }
      migrateTarget(json['image_generation_default']);
      final templates = json['agent_types'];
      if (templates is Map) {
        for (final item in templates.values.whereType<Map>()) {
          migrateTarget(item['image_generation_model']);
        }
      }
      final config = AppConfig.fromJson(json, defaultCorePort: paths.defaultPort);
      if (migrated) _write(file.path, json);
      return ConfigResult.ok(config);
    } on FormatException catch (e) {
      return ConfigResult.malformed('Invalid JSON in $resolvedPath: ${e.message}');
    } on TypeError catch (e) {
      return ConfigResult.malformed('Unexpected data structure in $resolvedPath: ${e.toString()}');
    }
  }

  static void save(AppConfig config, {String? configPath}) {
    final path = configPath ?? ConfigService.configPath;
    _write(path, config.toJson());
  }

  static void _write(String path, Map<String, dynamic> json) {
    final dir = Directory(path).parent;
    if (!dir.existsSync()) dir.createSync(recursive: true);
    final temp = File('$path.${const Uuid().v4()}.tmp');
    try {
      temp.writeAsStringSync(const JsonEncoder.withIndent('  ').convert(json), flush: true);
      temp.renameSync(path);
    } finally {
      if (temp.existsSync()) temp.deleteSync();
    }
  }
}
