import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:path/path.dart' as p;

import '../models/app_config.dart';

enum RuntimeProfile { daily, dev, test }

class RuntimePaths {
  RuntimePaths._(
    this.profile,
    this.dataRoot,
    this.programRoot,
    this._ownedRoot,
    this.launchId,
    this.userHome,
    this._configuredCodexHome,
  );

  final RuntimeProfile profile;
  final String dataRoot;
  final String? programRoot;
  final Directory? _ownedRoot;
  final String? launchId;
  final String userHome;
  final String? _configuredCodexHome;
  String? _testPath;

  static RuntimePaths? _current;
  static RuntimePaths get current => _current ??= resolve();

  String get workspace => profile == RuntimeProfile.daily
      ? userHome
      : p.join(dataRoot, 'workspace');

  String get codexHome => profile == RuntimeProfile.daily
      ? _configuredCodexHome ?? p.join(userHome, '.codex')
      : p.join(dataRoot, 'codex');

  /// Only interactive Codex processes use the user's native credential store.
  String get codexAccountHome => profile == RuntimeProfile.test
      ? codexHome
      : _configuredCodexHome ?? p.join(userHome, '.codex');

  int get defaultPort => switch (profile) {
    RuntimeProfile.daily => AppConfig.kDefaultCorePort,
    RuntimeProfile.dev => AppConfig.kDevCorePort,
    RuntimeProfile.test => 0,
  };

  static String readHome(Map<String, String> env) {
    if (!Platform.isWindows) return env['HOME'] ?? '';
    final home = env['USERPROFILE'];
    if (home != null && home.isNotEmpty) return home;
    return '${env['HOMEDRIVE'] ?? ''}${env['HOMEPATH'] ?? ''}';
  }

  static RuntimePaths resolve({
    String? profile,
    String? testParent,
    RuntimeProfile defaultProfile = RuntimeProfile.daily,
    Map<String, String>? environment,
  }) {
    final env = environment ?? Platform.environment;
    final rawProfile =
        profile ?? env['ALIASAGENT_PROFILE'] ?? defaultProfile.name;
    final selected = RuntimeProfile.values.asNameMap()[rawProfile];
    if (selected == null) throw FormatException('Unknown profile: $rawProfile');
    if (testParent != null && selected != RuntimeProfile.test) {
      throw const FormatException('--data-root requires --profile test');
    }

    final home = readHome(env);
    final daily = canonicalPath(p.join(home, '.aliasagent'));
    final dev = canonicalPath(p.join(home, '.aliasagent-dev'));
    final rawProgram = env['ALIASAGENT_PROGRAM_ROOT'];
    final program = rawProgram == null ? null : canonicalPath(rawProgram);
    final inherited = profile == null || env['ALIASAGENT_PROFILE'] == rawProfile
        ? env['ALIASAGENT_DATA_ROOT']
        : null;
    Directory? owned;
    final String root;
    if (selected == RuntimeProfile.test &&
        (testParent != null || inherited == null)) {
      final parent = canonicalPath(testParent ?? Directory.systemTemp.path);
      rejectOverlap(parent, daily, 'test parent');
      rejectOverlap(parent, dev, 'test parent');
      if (program != null) rejectOverlap(parent, program, 'test parent');
      final directory = Directory(parent)..createSync(recursive: true);
      owned = directory.createTempSync('aliasagent-test-');
      root = canonicalPath(owned.path);
    } else {
      root = canonicalPath(
        inherited ?? (selected == RuntimeProfile.dev ? dev : daily),
      );
    }

    if (selected != RuntimeProfile.daily) {
      rejectOverlap(root, daily, 'profile data root');
    }
    if (selected == RuntimeProfile.test) {
      rejectOverlap(root, dev, 'profile data root');
    }
    if (program != null) rejectOverlap(root, program, 'profile data root');
    return RuntimePaths._(
      selected,
      root,
      program,
      owned,
      env['ALIASAGENT_LAUNCH_ID'],
      home,
      (env['CODEX_HOME'] ?? '').trim().isEmpty ? null : env['CODEX_HOME'],
    );
  }

  static String canonicalPath(String path) {
    if (!p.isAbsolute(path) ||
        (Platform.isWindows && p.rootPrefix(path).length < 3)) {
      throw FormatException('An absolute path is required: $path');
    }
    // Resolve existing ancestors before applying the remainder so directory
    // aliases and junctions also work for files that have yet to be created.
    var ancestor = p.normalize(path);
    final missing = <String>[];
    while (FileSystemEntity.typeSync(ancestor, followLinks: false) ==
        FileSystemEntityType.notFound) {
      final name = p.basename(ancestor);
      if (Platform.isWindows && RegExp(r'[:]|[ .]$').hasMatch(name)) {
        throw FormatException('Ambiguous Windows path: $path');
      }
      missing.add(name);
      final parent = p.dirname(ancestor);
      if (parent == ancestor) throw FormatException('Invalid path: $path');
      ancestor = parent;
    }
    final resolved = File(ancestor).resolveSymbolicLinksSync();
    return p.joinAll([resolved, ...missing.reversed]);
  }

  static bool contains(String parent, String child) {
    if (Platform.isWindows) {
      parent = parent.toLowerCase();
      child = child.toLowerCase();
    }
    return parent == child || p.isWithin(parent, child);
  }

  static void rejectOverlap(String path, String protected, String label) {
    if (contains(protected, path) || contains(path, protected)) {
      throw FormatException('$label overlaps protected directory: $path');
    }
  }

  String? validateOverride(String? path, {bool web = false}) {
    if (path == null) return null;
    final resolved = canonicalPath(
      profile == RuntimeProfile.daily ? p.absolute(path) : path,
    );
    if (profile == RuntimeProfile.daily) {
      if (programRoot != null &&
          (web
              ? !contains(programRoot!, resolved)
              : contains(programRoot!, resolved))) {
        throw const FormatException('Override conflicts with the program root');
      }
      return resolved;
    }
    if (web) {
      rejectOverlap(
        resolved,
        canonicalPath(p.join(userHome, '.aliasagent')),
        'web root',
      );
      if (programRoot != null && !contains(programRoot!, resolved)) {
        throw const FormatException('Web root must be inside the program root');
      }
    } else if (!contains(dataRoot, resolved) || contains(resolved, dataRoot)) {
      throw const FormatException(
        'Override must be inside the profile data root',
      );
    } else {
      _rejectSharedDataFile(resolved);
    }
    return resolved;
  }

  void _rejectSharedDataFile(String path) {
    if (!File(path).existsSync()) return;
    for (final home in [
      p.join(userHome, '.aliasagent'),
      if (profile == RuntimeProfile.test) p.join(userHome, '.aliasagent-dev'),
    ]) {
      for (final name in [
        'config.json',
        'core.lock',
        'aliasagent.db',
        'aliasagent.db-shm',
        'aliasagent.db-wal',
        'aliasagent.db-journal',
      ]) {
        final other = p.join(home, name);
        if (File(other).existsSync() &&
            FileSystemEntity.identicalSync(path, other)) {
          throw const FormatException(
            'Profile path aliases a persistent data file',
          );
        }
      }
    }
  }

  Map<String, String> get subprocessEnvironment => {
    if (profile != RuntimeProfile.daily)
      for (final entry in Platform.environment.entries)
        if (!RegExp(
          r'key|token|secret|credential|password|codex_home|aliasagent_live|^git_config_',
          caseSensitive: false,
        ).hasMatch(entry.key))
          entry.key: entry.value,
    if (_testPath != null) 'PATH': _testPath!,
    ...childContext,
    if (profile != RuntimeProfile.daily) 'CODEX_HOME': codexHome,
  };

  Map<String, String> get childContext => {
    'ALIASAGENT_PROFILE': profile.name,
    'ALIASAGENT_DATA_ROOT': dataRoot,
    'ALIASAGENT_PROGRAM_ROOT': ?programRoot,
  };

  void activate({String? testToolDirectory}) {
    final expectedLock = p.join(dataRoot, 'core.lock');
    final resolvedLock = canonicalPath(expectedLock);
    if (!contains(expectedLock, resolvedLock) ||
        !contains(resolvedLock, expectedLock)) {
      throw FormatException('Invalid core lock path: $resolvedLock');
    }
    if (profile != RuntimeProfile.daily || programRoot != null) {
      for (final name in [
        'workspace',
        'core.lock',
        'config.json',
        'aliasagent.db',
        'logs',
        'attachments',
        'skills',
        'spill',
        'external',
        'codex',
        'crashes',
        'backups',
        'core.heartbeat',
        'core.vmuri',
        'aliasagent.db-shm',
        'aliasagent.db-wal',
        'aliasagent.db-journal',
      ]) {
        validateOverride(p.join(dataRoot, name));
      }
    }
    _current = this;
    if (profile != RuntimeProfile.daily) {
      Directory(workspace).createSync(recursive: true);
    }
    for (final entry in childContext.entries) {
      _setProcessEnvironment(entry.key, entry.value);
    }
    if (profile == RuntimeProfile.test && testToolDirectory != null) {
      final separator = Platform.isWindows ? ';' : ':';
      final inheritedPath = Platform.environment['PATH'] ?? '';
      _testPath = '$testToolDirectory$separator$inheritedPath';
      _setProcessEnvironment('PATH', _testPath);
    }
    if (programRoot == null) {
      _setProcessEnvironment('ALIASAGENT_PROGRAM_ROOT', null);
    }
  }

  void dispose() {
    if (_ownedRoot?.existsSync() ?? false) {
      _ownedRoot!.deleteSync(recursive: true);
    }
  }
}

void _setProcessEnvironment(String key, String? value) {
  if (Platform.isWindows) {
    final set = DynamicLibrary.open('kernel32.dll')
        .lookupFunction<
          Int32 Function(Pointer<Utf16>, Pointer<Utf16>),
          int Function(Pointer<Utf16>, Pointer<Utf16>)
        >('SetEnvironmentVariableW');
    final name = key.toNativeUtf16();
    final text = value?.toNativeUtf16() ?? nullptr;
    try {
      if (set(name, text) == 0 && value != null) {
        throw StateError('Could not set process environment variable $key');
      }
    } finally {
      calloc.free(name);
      if (text != nullptr) calloc.free(text);
    }
  } else {
    final library = DynamicLibrary.process();
    final name = key.toNativeUtf8();
    final text = value?.toNativeUtf8();
    try {
      final result = text == null
          ? library.lookupFunction<
              Int32 Function(Pointer<Utf8>),
              int Function(Pointer<Utf8>)
            >('unsetenv')(name)
          : library.lookupFunction<
              Int32 Function(Pointer<Utf8>, Pointer<Utf8>, Int32),
              int Function(Pointer<Utf8>, Pointer<Utf8>, int)
            >('setenv')(name, text, 1);
      if (result != 0) {
        throw StateError('Could not set process environment variable $key');
      }
    } finally {
      calloc.free(name);
      if (text != null) calloc.free(text);
    }
  }
}
