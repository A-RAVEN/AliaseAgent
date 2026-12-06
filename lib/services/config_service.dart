import 'dart:convert';
import 'dart:io';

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
      return ConfigResult.ok(AppConfig.fromJson(json, defaultCorePort: paths.defaultPort));
    } on FormatException catch (e) {
      return ConfigResult.malformed('Invalid JSON in $resolvedPath: ${e.message}');
    } on TypeError catch (e) {
      return ConfigResult.malformed('Unexpected data structure in $resolvedPath: ${e.toString()}');
    }
  }

  static void save(AppConfig config, {String? configPath}) {
    final path = configPath ?? ConfigService.configPath;
    final dir = Directory(path).parent;
    if (!dir.existsSync()) dir.createSync(recursive: true);
    File(path).writeAsStringSync(const JsonEncoder.withIndent('  ').convert(config.toJson()));
  }
}
