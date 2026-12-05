// Windows 中文路径经**真实 sidecar.dll + 实际桥接**的往返回归
// （change improve-chat-tool-experience，tasks 2.2）。
//
// 覆盖哪几件事（共用用例时要说清，否则"它到底测了啥"无法核对）：
//   1. 中文工作区里 `write_file` 能创建“资料/嵌套中文名/笔记.txt”，落盘字节正确；
//   2. `list_dir` 返回的中文名与写入名逐字相同；
//   3. `glob_file` / `grep_file` 返回的原路径（不是另拼一个）交给 `read_file`
//      能打开同一文件；
//   4. 用 `grep_file` 返回的路径 `edit_file`，改后内容同时经 `read_file` 与
//      Dart 的 `File.readAsStringSync` 核对；
//   5. 越界相对路径仍被拒绝且不落文件；中文名的缺失文件报原路径；
//   6. ASCII 路径在同一中文工作区里照常工作（回归）。
//
// 跑法（原生库必须是最新构建）：
//   powershell -NoProfile -File scripts\sync_sidecar_dll.ps1
//   flutter test test/integration/unicode_workspace_bridge_test.dart
//
// 输出：会打印本次**实际加载的 sidecar.dll 路径**与每条路径的 UTF-16 码元，
// 失败时能分辨"文件没找到"与"路径在某一层被换成了别的字符"。
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/services/sidecar_bridge.dart';

/// 读取 Windows 已加载模块的完整路径。`DynamicLibrary.open(SidecarBridge.instance.libraryPath)`
/// 是按裸名字加载的，实际命中的文件由加载时的搜索路径决定，所以这里问
/// kernel32 要真实路径，而不是猜仓库根那一份。
String _loadedSidecarPath() {
  try {
    final kernel32 = DynamicLibrary.open('kernel32.dll');
    final getModuleHandle = kernel32.lookupFunction<
        IntPtr Function(Pointer<Utf16>),
        int Function(Pointer<Utf16>)>('GetModuleHandleW');
    final getModuleHandleEx = kernel32.lookupFunction<
        Int32 Function(Uint32, Pointer<Utf16>, Pointer<IntPtr>),
        int Function(int, Pointer<Utf16>, Pointer<IntPtr>)>(
        'GetModuleHandleExW');
    final getModuleFileName = kernel32.lookupFunction<
        Uint32 Function(IntPtr, Pointer<Utf16>, Uint32),
        int Function(int, Pointer<Utf16>, int)>('GetModuleFileNameW');

    int module = 0;
    final namePtr = 'sidecar.dll'.toNativeUtf16();
    final moduleOut = calloc<IntPtr>();
    try {
      module = getModuleHandle(namePtr);
      if (module == 0) {
        // Fallback: locate the module from an exported symbol address. This
        // works even if the loader recorded the file under another base name.
        final lib = DynamicLibrary.open(SidecarBridge.instance.libraryPath);
        final ping = lib.lookup<NativeFunction<Void Function()>>('ping');
        getModuleHandleEx(0x00000006, // FROM_ADDRESS | UNCHANGED_REFCOUNT
            Pointer<Utf16>.fromAddress(ping.address), moduleOut);
        module = moduleOut.value;
      }
    } finally {
      calloc.free(moduleOut);
      malloc.free(namePtr);
    }
    if (module == 0) return '<module handle not found>';

    final buffer = calloc<Uint16>(32768);
    try {
      final length = getModuleFileName(module, buffer.cast<Utf16>(), 32768);
      if (length == 0) return '<GetModuleFileNameW returned 0>';
      return buffer.cast<Utf16>().toDartString(length: length);
    } finally {
      calloc.free(buffer);
    }
  } catch (e) {
    return '<无法读取加载路径: $e>';
  }
}

String _codeUnits(String s) =>
    s.codeUnits.map((u) => u.toRadixString(16).padLeft(4, '0')).join(' ');

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

void main() {
  if (!Platform.isWindows) {
    test('中文工作区原生路径回归（仅 Windows）', () {},
        skip: 'Windows-only: 该缺陷位于 Win32 路径转换');
    return;
  }

  late SidecarBridge bridge;
  late Directory root;
  late Directory workspace;
  const ctx = 'unicode-path-it';

  setUpAll(() async {
    bridge = SidecarBridge.instance;
    final loaded = _loadedSidecarPath();
    _obs('实际加载的 sidecar.dll', loaded);
    expect(loaded.toLowerCase(), contains('sidecar.dll'),
        reason: '必须能报告实际加载的库位置（任务 2.2 的证据要求）');
  });

  setUp(() async {
    root = Directory.systemTemp.createTempSync('aliasagent_unicode_it_');
    workspace = Directory(p.join(root.path, '中文工作区'))
      ..createSync(recursive: true);
    await bridge.ensureContext(ctx, defaultWorkspace: workspace.path);
    final setError = bridge.setWorkspace(ctx, workspace.path);
    expect(setError == null || setError.isEmpty, isTrue,
        reason: '中文工作区必须能被 set_workspace 接受: $setError');
    _obs('工作区', workspace.path);
    _obs('工作区码元', _codeUnits(workspace.path));
  });

  tearDown(() async {
    try {
      if (root.existsSync()) root.deleteSync(recursive: true);
    } catch (_) {
      // 清理失败不影响判据
    }
  });

  tearDownAll(() async {
    await bridge.disposeContext(ctx);
  });

  test('写→列目录→glob→grep→按搜索返回的原路径读→编辑→回读', () async {
    const relFile = '资料/嵌套中文名/笔记.txt';
    const seededRel = '资料/预置.txt';
    const content = '中文内容 BLUE-314\n';

    // 0. 工作区里**预置**一个真实 UTF-8 中文名文件（由测试自己创建，不经工具），
    //    正是验收记录里“工作区预置笔记.txt，read_file 报不存在”的形态。
    final seeded = File(p.join(workspace.path, '资料', '预置.txt'))
      ..createSync(recursive: true)
      ..writeAsStringSync('SEEDED-中文\n');
    _obs('预置文件', seeded.path);
    _obs('预置文件码元', _codeUnits(seeded.path));

    // ---- 1. 写入（同时创建两级中文目录） ----
    final written = jsonDecode(
        bridge.writeFile(ctx, jsonEncode({'path': relFile, 'content': content})))
        as Map<String, dynamic>;
    _obs('write_file 返回', written);
    expect(written['ok'], isTrue, reason: '中文路径写入必须成功: $written');
    final absolute = written['path'] as String;
    _obs('write_file 绝对路径', absolute);
    _obs('write_file 绝对路径码元', _codeUnits(absolute));
    expect(absolute.endsWith(relFile), isTrue,
        reason: '返回的绝对路径必须以原中文相对路径结尾: $absolute');
    expect(File(absolute).readAsStringSync(), content);

    // 预置文件（不是工具写的）必须能被 read_file 打开。
    final seededRead =
        jsonDecode(bridge.readFile(ctx, seededRel)) as Map<String, dynamic>;
    _obs('read_file(预置文件) 返回', seededRead);
    expect(seededRead['ok'], isTrue,
        reason: '工作区预置的中文名文件必须可直接读取: $seededRead');
    expect((seededRead['content'] as String).contains('SEEDED-中文'), isTrue);

    // ---- 2. 列目录 ----
    final rootListing = jsonDecode(bridge.listDir(ctx, '.'))
        as Map<String, dynamic>;
    final rootEntries = jsonDecode(rootListing['content'] as String) as List;
    _obs('list_dir(.) 名称', rootEntries.map((e) => (e as Map)['name']).toList());
    expect(
        rootEntries.any((e) =>
            (e as Map)['name'] == '资料' && e['type'] == 'directory'),
        isTrue,
        reason: '中文目录名必须原样返回: $rootEntries');

    final dirListing =
        jsonDecode(bridge.listDir(ctx, '资料')) as Map<String, dynamic>;
    final dirEntries = jsonDecode(dirListing['content'] as String) as List;
    _obs('list_dir(资料) 名称',
        dirEntries.map((e) => (e as Map)['name']).toList());
    expect(
        dirEntries.any((e) =>
            (e as Map)['name'] == '嵌套中文名' && e['type'] == 'directory'),
        isTrue,
        reason: '嵌套中文目录名必须原样返回: $dirEntries');
    expect(
        dirEntries.any(
            (e) => (e as Map)['name'] == '预置.txt' && e['type'] == 'file'),
        isTrue,
        reason: '预置的中文文件名必须原样列出: $dirEntries');

    final nestedListing = jsonDecode(bridge.listDir(ctx, '资料/嵌套中文名'))
        as Map<String, dynamic>;
    final nestedEntries =
        jsonDecode(nestedListing['content'] as String) as List;
    _obs('list_dir(资料/嵌套中文名) 名称',
        nestedEntries.map((e) => (e as Map)['name']).toList());
    expect(
        nestedEntries.any(
            (e) => (e as Map)['name'] == '笔记.txt' && e['type'] == 'file'),
        isTrue,
        reason: '中文文件名必须原样返回: $nestedEntries');

    // ---- 3. glob_file 返回原路径 ----
    final globbed = jsonDecode(bridge.globFile(
        ctx, jsonEncode({'pattern': '*.txt', 'max_results': 50})))
        as Map<String, dynamic>;
    _obs('glob_file 返回', globbed);
    expect(globbed['ok'], isTrue, reason: 'glob_file 必须成功: $globbed');
    final globPaths =
        (globbed['paths'] as List).map((e) => e as String).toList();
    for (final path in globPaths) {
      _obs('glob 路径', path);
      _obs('glob 路径码元', _codeUnits(path));
    }
    expect(globPaths, contains(relFile),
        reason: 'glob_file 返回的路径必须与写入路径逐字相同');
    expect(globPaths, contains(seededRel),
        reason: 'glob_file 必须也找出预置的中文名文件');
    final globPath = globPaths.firstWhere((path) => path == relFile);
    final globRead =
        jsonDecode(bridge.readFile(ctx, globPath)) as Map<String, dynamic>;
    _obs('read_file(glob 返回路径) 返回', globRead);
    expect(globRead['ok'], isTrue,
        reason: 'glob_file 返回的原路径必须能被 read_file 打开: $globRead');

    // ---- 4. grep_file 返回原路径，直接用于 read_file ----
    final grepped = jsonDecode(bridge.grepFile(
        ctx, jsonEncode({'pattern': 'BLUE-314', 'glob': '*.txt'})))
        as Map<String, dynamic>;
    _obs('grep_file 返回', grepped);
    expect(grepped['ok'], isTrue, reason: 'grep_file 必须成功: $grepped');
    final matches = grepped['matches'] as List;
    expect(matches, isNotEmpty, reason: '中文路径里的内容必须搜得到');
    final grepPath = (matches.first as Map)['path'] as String;
    _obs('grep 路径', grepPath);
    _obs('grep 路径码元', _codeUnits(grepPath));
    expect(grepPath, relFile, reason: 'grep_file 返回的路径必须与写入路径逐字相同');

    // 用搜索返回的**原路径**回读（不是另拼一份）。
    final readBack =
        jsonDecode(bridge.readFile(ctx, grepPath)) as Map<String, dynamic>;
    _obs('read_file(搜索返回路径) 返回', readBack);
    expect(readBack['ok'], isTrue,
        reason: '搜索返回的路径必须能被 read_file 打开: $readBack');
    expect((readBack['content'] as String).contains('BLUE-314'), isTrue);

    // ---- 5. 用 grep 返回路径编辑，再回读 + 直接读盘核对 ----
    final edited = jsonDecode(bridge.editFile(
        ctx,
        jsonEncode({
          'path': grepPath,
          'edits': [
            {'old_text': 'BLUE-314', 'new_text': 'GREEN-271'}
          ],
        }))) as Map<String, dynamic>;
    _obs('edit_file 返回', edited);
    expect(edited['ok'], isTrue, reason: '中文路径编辑必须成功: $edited');
    expect(edited['replacements'], 1);

    final readAfter =
        jsonDecode(bridge.readFile(ctx, grepPath)) as Map<String, dynamic>;
    _obs('编辑后 read_file 内容', readAfter['content']);
    expect((readAfter['content'] as String).contains('GREEN-271'), isTrue);
    expect((readAfter['content'] as String).contains('BLUE-314'), isFalse);
    final onDisk = File(absolute).readAsStringSync();
    _obs('编辑后磁盘字节', onDisk);
    expect(onDisk.contains('GREEN-271'), isTrue);
    expect(onDisk.contains('BLUE-314'), isFalse);
  });

  test('越界请求仍被拒绝、缺失中文路径按原样报错', () async {
    final outside = File(p.join(root.path, 'outside.txt'))
      ..writeAsStringSync('OUTSIDE');

    final readOut =
        jsonDecode(bridge.readFile(ctx, '../outside.txt')) as Map<String, dynamic>;
    _obs('读越界返回', readOut);
    expect(readOut['ok'], isFalse);
    expect(readOut['error'], 'Access denied: path outside workspace');
    expect(outside.existsSync(), isTrue); // 文件在，只是拒绝读

    final escaped = File(p.join(root.path, 'escape-中文.txt'));
    final writeOut = jsonDecode(bridge.writeFile(
        ctx, jsonEncode({'path': '../escape-中文.txt', 'content': 'x'})))
        as Map<String, dynamic>;
    _obs('写越界返回', writeOut);
    expect(writeOut['ok'], isFalse);
    expect(writeOut['error'], 'Access denied: path outside workspace');
    expect(escaped.existsSync(), isFalse, reason: '越界写入不许落盘');

    final missing =
        jsonDecode(bridge.readFile(ctx, '资料/不存在.txt')) as Map<String, dynamic>;
    _obs('读缺失返回', missing);
    expect(missing['ok'], isFalse);
    expect(missing['error'], 'File not found: 资料/不存在.txt');

    final missingDir =
        jsonDecode(bridge.listDir(ctx, '资料')) as Map<String, dynamic>;
    // 上面没有创建“资料”，所以这里必须是目录不存在而不是乱码路径。
    expect(missingDir['ok'], isFalse);
    expect(missingDir['error'], 'Directory not found: 资料');
  });

  test('ASCII 路径在同一中文工作区仍然正常（回归）', () async {
    final written = jsonDecode(bridge.writeFile(
        ctx, jsonEncode({'path': 'plain.txt', 'content': 'ASCII-OK\n'})))
        as Map<String, dynamic>;
    _obs('write plain.txt', written);
    expect(written['ok'], isTrue);

    final listing = jsonDecode(bridge.listDir(ctx, '.')) as Map<String, dynamic>;
    final entries = jsonDecode(listing['content'] as String) as List;
    expect(
        entries.any(
            (e) => (e as Map)['name'] == 'plain.txt' && e['type'] == 'file'),
        isTrue);

    final readBack =
        jsonDecode(bridge.readFile(ctx, 'plain.txt')) as Map<String, dynamic>;
    expect(readBack['ok'], isTrue);
    expect((readBack['content'] as String).contains('ASCII-OK'), isTrue);

    final edited = jsonDecode(bridge.editFile(
        ctx,
        jsonEncode({
          'path': 'plain.txt',
          'edits': [
            {'old_text': 'ASCII-OK', 'new_text': 'ASCII-EDITED'}
          ],
        }))) as Map<String, dynamic>;
    expect(edited['ok'], isTrue, reason: 'ASCII 路径编辑必须照常工作: $edited');
    expect(
        File(p.join(workspace.path, 'plain.txt')).readAsStringSync(),
        'ASCII-EDITED\n');
  });
}
