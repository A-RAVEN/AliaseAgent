// 程序图标守卫（change `gui-polish-batch` 任务 5.3 / design D7）。
//
// 只核能核到的事实：Flutter runner 的程序图标就是品牌 ICO、四档尺寸齐全且 32bpp、
// `Runner.rc` 的 `IDI_APP_ICON` 仍指向那个文件。图标观感不在这一层（5.5 用 read_image）。
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('品牌 ICO 与 Flutter runner 图标逐字节一致', () {
    final brand = File('assets/brand/alias-agent-icon.ico');
    final runner = File('windows/runner/resources/app_icon.ico');
    // ignore: avoid_print
    print('[app-icon] brand exists=${brand.existsSync()} '
        'runner exists=${runner.existsSync()}');
    expect(brand.existsSync(), isTrue,
        reason: '缺少 assets/brand/alias-agent-icon.ico（先跑 node scripts/generate_app_icon.mjs）');
    expect(runner.existsSync(), isTrue,
        reason: '缺少 windows/runner/resources/app_icon.ico（先跑 node scripts/generate_app_icon.mjs）');
    final brandBytes = brand.readAsBytesSync();
    final runnerBytes = runner.readAsBytesSync();
    // ignore: avoid_print
    print('[app-icon] brand=${brandBytes.length}B runner=${runnerBytes.length}B');
    expect(brandBytes, isNotEmpty, reason: '品牌 ICO 不得为空');
    expect(runnerBytes, isNotEmpty, reason: 'Flutter runner 图标不得为空');
    expect(runnerBytes, equals(brandBytes),
        reason: 'Flutter runner 图标必须与品牌 ICO 逐字节相同（不是 Flutter 默认 logo）');
  });

  test('ICO 目录含 16/32/48/256 四档且全部 32bpp', () {
    final bytes = File('assets/brand/alias-agent-icon.ico').readAsBytesSync();
    expect(bytes, isNotEmpty,
        reason: '缺少 assets/brand/alias-agent-icon.ico（先跑 node scripts/generate_app_icon.mjs）');
    final data = ByteData.sublistView(bytes);
    expect(data.getUint16(0, Endian.little), 0, reason: 'ICONDIR reserved 必须为 0');
    expect(data.getUint16(2, Endian.little), 1, reason: 'ICONDIR type 必须为 1（图标）');
    final count = data.getUint16(4, Endian.little);
    final sizes = <int>[];
    final frames = <String>[];
    for (var index = 0; index < count; index += 1) {
      final entry = 6 + index * 16;
      final width = data.getUint8(entry);
      final height = data.getUint8(entry + 1);
      final bitCount = data.getUint16(entry + 6, Endian.little);
      // ICO 目录用 0 表示 256。
      final size = width == 0 ? 256 : width;
      final heightPx = height == 0 ? 256 : height;
      sizes.add(size);
      frames.add('${size}x$heightPx@${bitCount}bpp');
      expect(bitCount, 32, reason: '第 $index 帧必须 32bpp（BMP 帧，不用 PNG-in-ICO）');
      expect(heightPx, size, reason: 'ICO 帧必须正方形');
    }
    // ignore: avoid_print
    print('[app-icon] ICO count=$count frames=${frames.join(', ')}');
    expect(count, 4, reason: 'ICO 必须恰好四帧');
    expect(sizes.toSet(), {16, 32, 48, 256}, reason: 'ICO 必须含 16/32/48/256 四档');
  });

  test('Runner.rc 的 IDI_APP_ICON 指向 resources\\app_icon.ico', () {
    final rc = File('windows/runner/Runner.rc').readAsStringSync();
    final match = RegExp(r'IDI_APP_ICON\s+ICON\s+"([^"]+)"').firstMatch(rc);
    // ignore: avoid_print
    print('[app-icon] Runner.rc IDI_APP_ICON=${match?.group(1)}');
    expect(match, isNotNull, reason: 'Runner.rc 必须仍声明 IDI_APP_ICON');
    expect(match!.group(1), r'resources\\app_icon.ico',
        reason: 'IDI_APP_ICON 必须指向 runner 资源目录里的 app_icon.ico');
  });
}
