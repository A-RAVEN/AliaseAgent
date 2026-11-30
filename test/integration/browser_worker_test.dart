import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

/// Worker-layer tests for scripts/browser_worker.py (add-browser-tool).
///
/// Spawns the persistent Playwright worker DIRECTLY (bypasses the C++ sidecar)
/// and drives browser_navigate / browser_click / browser_type / browser_snapshot.
/// It reads the worker's stderr `browser-record:` lines to assert the stay-hidden
/// guarantees and that the counters stay OUT of the model-visible snapshot text.
///
/// On `raise_count`: it is a VACUOUS signal -- the worker has no writer for that
/// counter (only an init and a read), so `raise_count == 0` holds no matter what
/// the code does (already recorded under task 7.8). It is kept as a cheap
/// regression tripwire, but the ENFORCEABLE stay-hidden guard is the source scan
/// in the "no bring_to_front" test below, which is why that test also checks
/// sidecar/src -- a raise could equally be introduced on the C++ side.
///
/// On `tabs`: design 甲 FOLLOWS a newly-opened page, so multi-tab is EXPECTED.
/// `tabs == 1` is asserted only for a fresh session that navigated to one page;
/// it is NOT a general stay-hidden guarantee (see the design-甲 test below).
///
/// Requires a usable Python + Playwright + Edge/Chromium; auto-skips otherwise
/// (external/unavailable, TESTING.md §3.2).
void main() {
  Process? proc;
  StreamSubscription<String>? stdoutSub;
  StreamSubscription<String>? stderrSub;
  final sentLines = <String>[];
  final pendingReads = <Completer<String>>[];
  final records = <Map<String, dynamic>>[];
  // 每个上下文要在 worker 里显式 open 一次（change add-context-handles：未知
  // 上下文不再被隐式创建）。测试体里的命令不带 ctx 时用这个缺省上下文。
  final openedCtxs = <String>{};
  const defaultCtx = 'test-ctx';
  var unavailable = false;

  setUp(() async {
    final python = _probePython();
    if (python == null) {
      unavailable = true;
      return;
    }
    final script = _resolveScript();
    if (script == null) {
      unavailable = true;
      return;
    }
    final p = await Process.start(python, [script.path]);
    proc = p;
    // stdout: one response line per command; complete the OLDEST pending read.
    stdoutSub = p.stdout.transform(utf8.decoder).transform(LineSplitter()).listen((line) {
      if (line.trim().isEmpty) return;
      if (pendingReads.isNotEmpty) {
        pendingReads.removeAt(0).complete(line);
      } else {
        sentLines.add(line); // unexpected extra — buffer defensively
      }
    });
    stderrSub = p.stderr.transform(utf8.decoder).transform(LineSplitter()).listen((line) {
      if (line.startsWith('browser-record: ')) {
        try {
          records.add(jsonDecode(line.substring('browser-record: '.length)) as Map<String, dynamic>);
        } catch (_) {}
      }
    });
  });

  tearDown(() async {
    try { proc?.stdin.close(); } catch (_) {}
    await stdoutSub?.cancel();
    await stderrSub?.cancel();
    try { proc?.kill(); } catch (_) {}
    try { await proc?.exitCode.timeout(const Duration(seconds: 5)); } catch (_) {}
    proc = null;
    records.clear();
    pendingReads.clear();
    sentLines.clear();
    openedCtxs.clear();
  });

  Future<String> sendRaw(Map<String, dynamic> cmd) async {
    // [OBS] emit the actual command before asserting, so a failure is attributable.
    debugPrint('[OBS] worker cmd -> ${jsonEncode(cmd)}');
    proc!.stdin.writeln(jsonEncode(cmd));
    proc!.stdin.flush();
    final completer = Completer<String>();
    pendingReads.add(completer);
    return completer.future.timeout(const Duration(seconds: 45),
        onTimeout: () => '{"ok":false,"error":"worker response timeout"}');
  }

  /// 发一条命令；需要上下文的命令会先为这个 ctx 发一次显式 `open`（C++ 侧做的是
  /// 同一件事：每个上下文的首次命令之前先发 open，未知 ctx 不隐式创建）。
  Future<String> send(Map<String, dynamic> cmd, {String ctx = defaultCtx}) async {
    const needsCtx = {'navigate', 'click', 'type', 'snapshot', 'screenshot', 'relaunch'};
    if (needsCtx.contains(cmd['cmd']) && !openedCtxs.contains(ctx)) {
      openedCtxs.add(ctx);
      final openResp = await sendRaw({'cmd': 'open', 'ctx': ctx});
      debugPrint('[OBS] worker open($ctx) -> $openResp');
    }
    return sendRaw({...cmd, 'ctx': ctx});
  }

  test('browser_worker: available probe reports present', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    final resp = jsonDecode(await send({'cmd': 'available'}));
    debugPrint('[OBS] worker available -> ${jsonEncode(resp)}');
    expect(resp['ok'], isTrue);
    expect(resp['available'], isTrue);
  });

  // change add-context-handles 任务 1.8 的验收：一个 browser 进程 + 每个上下文
  // 一个 BrowserContext；stats 能证明两页共用一个浏览器进程；未知 ctx 不得被
  // 隐式创建。
  test('browser_worker: 两个上下文各读各页，stats 报告同一个 browser_pid', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    final urlA = 'data:text/html,${Uri.encodeComponent("<h1>PAGE-ALPHA</h1>")}';
    final urlB = 'data:text/html,${Uri.encodeComponent("<h1>PAGE-BETA</h1>")}';

    final navA = jsonDecode(await send({'cmd': 'navigate', 'url': urlA}, ctx: 'ctx-alpha'));
    final navB = jsonDecode(await send({'cmd': 'navigate', 'url': urlB}, ctx: 'ctx-beta'));
    debugPrint('[OBS] alpha -> ${jsonEncode(navA)}');
    debugPrint('[OBS] beta  -> ${jsonEncode(navB)}');
    expect(navA['ok'], isTrue);
    expect(navB['ok'], isTrue);
    expect((navA['snapshot'] as String).contains('PAGE-ALPHA'), isTrue);
    expect((navB['snapshot'] as String).contains('PAGE-BETA'), isTrue);

    // 乙的导航没有移动甲的页面。
    final snapA = jsonDecode(await send({'cmd': 'snapshot'}, ctx: 'ctx-alpha'));
    debugPrint('[OBS] alpha snapshot -> ${jsonEncode(snapA)}');
    expect((snapA['snapshot'] as String).contains('PAGE-ALPHA'), isTrue);
    expect((snapA['snapshot'] as String).contains('PAGE-BETA'), isFalse);

    final stats1 = jsonDecode(await send({'cmd': 'stats'}));
    final stats2 = jsonDecode(await send({'cmd': 'stats'}));
    debugPrint('[OBS] stats1 -> ${jsonEncode(stats1)} stats2 -> ${jsonEncode(stats2)}');
    expect(stats1['ok'], isTrue);
    expect(stats1['browser_pid'] as int, greaterThan(0),
        reason: 'stats must report a real browser process id');
    expect(stats2['browser_pid'], equals(stats1['browser_pid']),
        reason: '两个上下文必须共用一个浏览器进程');
    expect(stats1['contexts'] as int, greaterThanOrEqualTo(2));

    // 未 open 的 ctx：navigate 必须失败，且上下文数不增加。
    final unknown = jsonDecode(await sendRaw(
        {'cmd': 'navigate', 'ctx': 'never-opened', 'url': urlA}));
    debugPrint('[OBS] unknown ctx -> ${jsonEncode(unknown)}');
    expect(unknown['ok'], isFalse);
    expect(unknown['dead'], isTrue);
    final stats3 = jsonDecode(await send({'cmd': 'stats'}));
    expect(stats3['contexts'], equals(stats1['contexts']),
        reason: 'unknown ctx must not create a BrowserContext');
  });

  // change browser-headless-panel 任务 3.3：worker `screenshot` 命令。两个 context 的
  // 截图不许串；未知 ctx 走既有「send open first」失败路径（不隐式开会话）；
  // quality/maxWidth 生效（超范围忽略、回落不降采样）；record 只带数字、不带图像。
  test('browser_worker: screenshot 按 context 截各自页、参数生效、record 不含图像', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    String pageHtml(String name, String color) =>
        "<body style='margin:0;background:$color'><h1>$name</h1>"
        "<p>${'filler text ' * 40}</p></body>";
    final urlA = 'data:text/html,${Uri.encodeComponent(pageHtml('PAGE-ALPHA', '#ff0000'))}';
    final urlB = 'data:text/html,${Uri.encodeComponent(pageHtml('PAGE-BETA', '#0000ff'))}';

    final navA = jsonDecode(await send({'cmd': 'navigate', 'url': urlA}, ctx: 'shot-a'));
    final navB = jsonDecode(await send({'cmd': 'navigate', 'url': urlB}, ctx: 'shot-b'));
    debugPrint('[OBS] shot navigate A -> ${jsonEncode(navA)}');
    debugPrint('[OBS] shot navigate B -> ${jsonEncode(navB)}');
    expect(navA['ok'], isTrue);
    expect(navB['ok'], isTrue);

    final shotA = jsonDecode(await send({'cmd': 'screenshot'}, ctx: 'shot-a'))
        as Map<String, dynamic>;
    final shotB = jsonDecode(await send({'cmd': 'screenshot'}, ctx: 'shot-b'))
        as Map<String, dynamic>;
    debugPrint('[OBS] shot-A -> keys=${shotA.keys.toList()} url=${shotA['url']} '
        'bytes=${shotA['byteLength']} ${shotA['width']}x${shotA['height']}');
    debugPrint('[OBS] shot-B -> url=${shotB['url']} bytes=${shotB['byteLength']} '
        '${shotB['width']}x${shotB['height']}');

    // 响应形状 = web-core-shim delta 的八项，多一个都不行（图像只在 image 里）。
    expect(shotA.keys.toSet(),
        equals({'ok', 'image', 'mime', 'width', 'height', 'byteLength', 'url', 'title'}));
    expect(shotA['ok'], isTrue);
    expect(shotB['ok'], isTrue);
    expect(shotA['mime'], 'image/jpeg');
    expect(shotB['mime'], 'image/jpeg');
    // 各截各的页：url 就是各自刚导航到的页。
    expect(shotA['url'], urlA, reason: 'A 的截图必须是 A 的活跃页');
    expect(shotB['url'], urlB, reason: 'B 的截图必须是 B 的活跃页');
    final bytesA = base64Decode(shotA['image'] as String);
    final bytesB = base64Decode(shotB['image'] as String);
    debugPrint('[OBS] shot decoded bytes A=${bytesA.length} B=${bytesB.length}');
    expect(bytesA.length, shotA['byteLength'],
        reason: 'byteLength 必须是解码后字节数');
    expect(bytesA.sublist(0, 2), equals([0xff, 0xd8]), reason: 'JPEG SOI (ffd8)');
    expect(bytesB.sublist(0, 2), equals([0xff, 0xd8]));
    expect(bytesA, isNot(equals(bytesB)),
        reason: '两个 context 的页不同，截图像素/体积不许完全相同');
    expect(shotA['width'] as int, greaterThan(0));
    expect(shotA['height'] as int, greaterThan(0));

    // 未知 ctx：可归因失败，不隐式 open（上下文数不变）。
    final statsBefore = jsonDecode(await send({'cmd': 'stats'}));
    final unknown = jsonDecode(await sendRaw(
        {'cmd': 'screenshot', 'ctx': 'never-opened', 'quality': 60, 'maxWidth': 640}));
    debugPrint('[OBS] screenshot unknown ctx -> ${jsonEncode(unknown)}');
    expect(unknown['ok'], isFalse);
    expect(unknown['dead'], isTrue);
    expect('${unknown['error']}', contains('unknown context'));
    final statsAfter = jsonDecode(await send({'cmd': 'stats'}));
    expect(statsAfter['contexts'], statsBefore['contexts'],
        reason: '未知 ctx 的截图不得创建 BrowserContext');

    // 参数生效：maxWidth 降采样到 640（高度按比例），quality 30 比 90 小。
    final small = jsonDecode(await send(
        {'cmd': 'screenshot', 'quality': 30, 'maxWidth': 640}, ctx: 'shot-a'));
    final large = jsonDecode(await send(
        {'cmd': 'screenshot', 'quality': 90, 'maxWidth': 640}, ctx: 'shot-a'));
    debugPrint('[OBS] shot small(q30,w640) -> ${small['width']}x${small['height']} '
        'bytes=${small['byteLength']}');
    debugPrint('[OBS] shot large(q90,w640) -> ${large['width']}x${large['height']} '
        'bytes=${large['byteLength']}');
    expect(small['ok'], isTrue);
    expect(large['ok'], isTrue);
    expect(small['width'], 640, reason: 'maxWidth 必须把宽度降到 640');
    expect(small['height'] as int, greaterThan(0));
    expect(small['height'] as int, lessThan(shotA['height'] as int),
        reason: '等比降采样：高度也要变小');
    expect(small['byteLength'] as int, lessThan(shotA['byteLength'] as int),
        reason: '降采样后的体积必须比原图小');
    expect(large['byteLength'] as int, greaterThan(small['byteLength'] as int),
        reason: '同一页同一宽度下 quality 90 必须比 30 大');

    // 超范围参数：忽略（不降采样、用平台默认质量），响应仍然成功。
    final fallback = jsonDecode(await send(
        {'cmd': 'screenshot', 'quality': 0, 'maxWidth': -5}, ctx: 'shot-a'));
    debugPrint('[OBS] shot invalid params -> ${fallback['width']}x${fallback['height']} '
        'bytes=${fallback['byteLength']}');
    expect(fallback['ok'], isTrue);
    expect(fallback['width'], shotA['width'],
        reason: '非法 maxWidth 必须被忽略（不降采样），不是静默截成怪尺寸');
    expect(fallback['mime'], 'image/jpeg');

    // record：只带 command/ctx/ok/byteLength/尺寸，绝不带 base64 图像。
    await Future<void>.delayed(const Duration(milliseconds: 400));
    final shotRecords = records.where((e) => e['tool'] == 'screenshot').toList();
    debugPrint('[OBS] screenshot records: ${shotRecords.length}');
    for (final rec in shotRecords) {
      debugPrint('[OBS] shot record -> ${jsonEncode(rec)}');
    }
    expect(shotRecords.length, greaterThanOrEqualTo(5),
        reason: '每次 screenshot 必须写一条 record');
    final firstRec = shotRecords.first;
    expect(firstRec['byte_length'], shotA['byteLength']);
    expect(firstRec['image_width'], shotA['width']);
    expect(firstRec['image_height'], shotA['height']);
    expect(firstRec.containsKey('image'), isFalse,
        reason: 'record 里不许出现 image 字段');
    final encodedRecord = jsonEncode(firstRec);
    final imagePrefix = (shotA['image'] as String).substring(0, 48);
    expect(encodedRecord.contains(imagePrefix), isFalse,
        reason: 'record 里不许出现 base64 图像前缀');
  });

  test('browser_worker: navigate/click/type/snapshot persist + stay-hidden', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    const html = "<html><body><h1>Hello Browser</h1><input id='q'>"
        "<button id='b'>Go</button><p id='p1'>Alpha</p>"
        "<script>document.getElementById('b').addEventListener('click',"
        "function(){document.getElementById('p1').textContent='Clicked';})</script>"
        '</body></html>';
    final url = 'data:text/html,${Uri.encodeComponent(html)}';

    // navigate
    var r = jsonDecode(await send({'cmd': 'navigate', 'url': url}));
    debugPrint('[OBS] navigate result -> ${jsonEncode(r)}');
    expect(r['ok'], isTrue);
    expect((r['snapshot'] as String).contains('Hello Browser'), isTrue);
    // The model-visible response (worker stdout) must carry ONLY its documented
    // keys — every observability counter/flag lives on the stderr browser-record
    // channel (a leak would land in main.dart's content). This is a WHITELIST, not
    // the five-name blacklist it used to be: that blacklist could not catch a new
    // key (e.g. expected_new_tab_unfulfilled), which is exactly the leak this
    // change introduces. `divergent` / `note` are absent here because a fresh
    // session that just navigated matches its own expected state; they are not part
    // of this allow set.
    const allow = {'ok', 'url', 'title', 'snapshot', 'snapshot_len', 'truncated'};
    expect(r.keys.toSet(), equals(allow),
        reason: 'the model-visible response must carry exactly its documented keys — '
            'any extra key is a leaked counter/flag or an undocumented field');

    // type (fill #q)
    r = jsonDecode(await send({'cmd': 'type', 'selector': '#q', 'text': 'hi there'}));
    debugPrint('[OBS] type result -> ${jsonEncode(r)}');
    expect(r['ok'], isTrue);

    // click #b -> #p1 text becomes 'Clicked'
    r = jsonDecode(await send({'cmd': 'click', 'selector': '#b'}));
    debugPrint('[OBS] click result -> ${jsonEncode(r)}');
    expect(r['ok'], isTrue);
    expect((r['snapshot'] as String).contains('Clicked'), isTrue);

    // snapshot (re-read live)
    r = jsonDecode(await send({'cmd': 'snapshot'}));
    debugPrint('[OBS] snapshot result -> ${jsonEncode(r)}');
    expect(r['ok'], isTrue);
    expect((r['snapshot'] as String).trim(), isNotEmpty);

    // Allow the stderr records to arrive before asserting counters.
    await Future<void>.delayed(const Duration(milliseconds: 300));

    // [OBS] dump ALL fetched records BEFORE asserting, so a missing record is
    // attributable (TESTING.md §3.1: a failure must be traceable to the channel).
    debugPrint('[OBS] browser-record lines received: ${records.length}');
    for (final r in records) {
      debugPrint('[OBS] record -> ${jsonEncode(r)}');
    }
    final navigateRecord = records.where((e) => e['tool'] == 'navigate').firstOrNull;
    expect(navigateRecord, isNotNull, reason: 'expected a browser-record line');
    if (navigateRecord != null) {
      debugPrint('[OBS] navigate record -> ${jsonEncode(navigateRecord)}');
      // Stay-hidden tripwire. NOTE: raise_count has no writer in the worker, so
      // this is 0 regardless -- the enforceable guard is the source scan below.
      expect(navigateRecord['raise_count'], 0);
      // A fresh session that navigated once has exactly one tab. Design 甲 FOLLOWS
      // new tabs, so multi-tab is expected later and is NOT asserted against.
      expect(navigateRecord['tabs'], 1);
    }
  });

  test('browser_worker: click a target=_blank link FOLLOWS the new tab (design 甲)', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // A page whose result link opens a new tab (target=_blank). Design 甲: the
    // worker must FOLLOW that tab (make it the active page), so the snapshot
    // returns the LANDING page's content, not the original page's. Original
    // single-tab close is removed; tabs>1 is expected. A real http server is used
    // (NOT a data: URL href) because Chromium does not navigate a new tab to a
    // data: URL — a target=_blank data: href stays about:blank and would never
    // produce a readable landing page, so the follow can't be observed.
    final srv = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final base = 'http://127.0.0.1:${srv.port}';
    srv.listen((req) {
      final path = req.uri.path;
      final body = path == '/landing'
          ? "<html><body><h1>LANDING</h1><p>real result content</p></body></html>"
          : "<html><body><h1>Results</h1>"
              "<a id='r' target=_blank href='/landing'>result link</a>"
              '</body></html>';
      req.response
        ..statusCode = 200
        ..headers.contentType = ContentType.html
        ..write(body)
        ..close();
    });
    try {
      var r = jsonDecode(await send({'cmd': 'navigate', 'url': '$base/'}));
      debugPrint('[OBS] navigate -> ${jsonEncode(r)}');
      expect(r['ok'], isTrue);
      expect((r['snapshot'] as String).contains('Results'), isTrue);

      final sw = Stopwatch()..start();
      r = jsonDecode(await send({'cmd': 'click', 'selector': '#r'}));
      sw.stop();
      debugPrint('[OBS] click result link -> ${jsonEncode(r)} in ${sw.elapsedMilliseconds} ms');
      expect(r['ok'], isTrue);
      // This page registered WHILE the click was running, so the click was already
      // spent by the time the call returned: following it must cost no wait at all.
      // An implementation that waits first and only then looks would sit out the
      // whole 5s NEW_TAB_WAIT_SEC here — that is the mutation this pins down.
      expect(sw.elapsedMilliseconds, lessThan(3000),
          reason: 'a page that registered during the click must be followed without '
              'paying the wait window (the window is an upper bound, not a delay)');
      // The worker followed the new tab: the snapshot is the LANDING page, not the
      // original "Results" page. (The model-visible response does not carry the
      // counters, so tabs/adopted_tabs are read from the record channel below.)
      final snap = (r['snapshot'] as String? ?? '');
      expect(snap.contains('LANDING'), isTrue,
          reason: 'after clicking a target=_blank result, the worker must FOLLOW the '
              'new tab and snapshot the landing page, not the original results page');

      await Future<void>.delayed(const Duration(milliseconds: 300));
      debugPrint('[OBS] browser-record lines received: ${records.length}');
      for (final rec in records) {
        debugPrint('[OBS] record -> ${jsonEncode(rec)}');
      }
      final clickRec = records.where((e) => e['tool'] == 'click').firstOrNull;
      expect(clickRec, isNotNull, reason: 'expected a click browser-record');
      if (clickRec != null) {
        // Design 甲: the click followed a new tab (browser_opened/adopted_tabs > 0)
        // and multi-tab is expected (tabs may be > 1). This replaces the old
        // single-tab "popup_closed>0 && tabs==1" assertion.
        expect(clickRec['browser_opened'] as int, greaterThan(0),
            reason: 'the browser must have recorded the opened tab');
        expect(clickRec['adopted_tabs'] as int, greaterThan(0),
            reason: 'the click must have FOLLOWED the opened tab');
        expect(clickRec['tabs'] as int, greaterThanOrEqualTo(2));
      }
    } finally {
      await srv.close(force: true);
    }
  });

  test('browser_worker: a target=_blank page opening later than the ordinary wait is still followed',
      () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // RED first, then the guard. The ordinary wait window is NEW_PAGE_WAIT_SEC =
    // 1.0s; the wait for a click that the pre-click check judges as opening a new
    // page is NEW_TAB_WAIT_SEC = 5.0s. This page opens its tab 1.5s AFTER the
    // click (preventDefault + setTimeout(window.open)), so it is necessarily
    // later than the ordinary window and inside the longer one — the red does not
    // depend on how loaded the machine is.
    //
    // A real http server is used (NOT a data: URL href) because Chromium does not
    // navigate a new tab to a data: URL, and window.open('/landing') needs a real
    // origin.
    //
    // NOTE on the counters below: browser_opened / adopted_tabs / tabs are
    // per-PROCESS cumulative values (only __init__ zeroes them), and this file
    // spawns a fresh worker per test, so they start at 0 here. In one process a
    // second click cannot use the absolute value as "what this click did".
    const resultsPage = "<html><body><h1>Results</h1>"
        "<a id='slow' target=_blank href='/landing' "
        "onclick=\"event.preventDefault();setTimeout(function(){window.open('/landing');},1500);\">"
        'slow result link</a></body></html>';
    final srv = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final base = 'http://127.0.0.1:${srv.port}';
    srv.listen((req) {
      final body = req.uri.path == '/landing'
          ? "<html><body><h1>LANDING</h1><p>real result content</p></body></html>"
          : resultsPage;
      req.response
        ..statusCode = 200
        ..headers.contentType = ContentType.html
        ..write(body)
        ..close();
    });
    try {
      var r = jsonDecode(await send({'cmd': 'navigate', 'url': '$base/'}));
      debugPrint('[OBS] navigate -> ${jsonEncode(r)}');
      expect(r['ok'], isTrue);
      expect((r['snapshot'] as String).contains('Results'), isTrue);

      r = jsonDecode(await send({'cmd': 'click', 'selector': '#slow'}));
      debugPrint('[OBS] click slow link -> ${jsonEncode(r)}');
      final clickOk = r['ok'];
      final clickSnap = (r['snapshot'] as String? ?? '');

      // RED ATTRIBUTION — printed, never asserted. Wait until the 1.5s popup must
      // have happened, then take a second snapshot: its record shows tabs >= 2
      // (the new page DID open) while the click record shows browser_opened == 0
      // and adopted_tabs == 0 (this click did not follow it). Printing happens
      // BEFORE the assertions so a red run still emits the现场.
      //
      // adopted_tabs == 0 must NOT become an assertion: it holds only before the
      // fix. After the fix _adopted_tabs += 1 runs in the click branch and the
      // same key reads 1, so asserting it would make this case impossible to turn
      // green — and this case is the guard task 2.2 requires to go red→green.
      await Future<void>.delayed(const Duration(seconds: 2));
      final post = jsonDecode(await send({'cmd': 'snapshot'}));
      debugPrint('[OBS] post-popup snapshot -> ${jsonEncode(post)}');
      await Future<void>.delayed(const Duration(milliseconds: 300));
      debugPrint('[OBS] browser-record lines received: ${records.length}');
      for (final rec in records) {
        debugPrint('[OBS] record -> ${jsonEncode(rec)}');
      }

      // GREEN side — same口径 as the existing target=_blank case (six assertions
      // on the click side; the record-exists one is the前提 of the three counts).
      expect(clickOk, isTrue);
      expect(clickSnap.contains('LANDING'), isTrue,
          reason: 'a target=_blank page that opens later than the ordinary wait '
              'window must still be followed (the response must carry the landing '
              'page, not the page that was clicked)');
      final clickRec = records.where((e) => e['tool'] == 'click').firstOrNull;
      expect(clickRec, isNotNull, reason: 'expected a click browser-record');
      if (clickRec != null) {
        expect(clickRec['browser_opened'] as int, greaterThan(0),
            reason: 'the browser must have recorded the opened tab');
        expect(clickRec['adopted_tabs'] as int, greaterThan(0),
            reason: 'the click must have FOLLOWED the opened tab');
        expect(clickRec['tabs'] as int, greaterThanOrEqualTo(2));
      }
    } finally {
      await srv.close(force: true);
    }
  });

  test('browser_worker: a missing selector still fails as the selector timeout (the pre-check never replaces it)',
      () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // The pre-click check (reading the element's target) must be bounded and
    // non-waiting: if it waited like a normal Playwright read it would inherit the
    // 30s default, and pre-check 30s + click 30s = 60s hits the sidecar's
    // BROWSER_RESPONSE_TIMEOUT_MS kill limit while this file's own 45s read budget
    // returns "worker response timeout" first. Two assertions pin it down:
    //   ① the error is STILL the worker's selector timeout (not a pre-check
    //      exception, and not the 45s "worker response timeout" string), and
    //   ② the command's wall-clock time stays under 45s (asserted, not just
    //      printed — a print cannot fail).
    final r0 = jsonDecode(await send({'cmd': 'navigate', 'url': 'data:text/html,<h1>Pre</h1>'}));
    debugPrint('[OBS] navigate -> ${jsonEncode(r0)}');
    expect(r0['ok'], isTrue);

    final sw = Stopwatch()..start();
    final r = jsonDecode(await send({'cmd': 'click', 'selector': '#nope'}));
    sw.stop();
    debugPrint('[OBS] missing-selector click -> ${jsonEncode(r)} '
        'in ${sw.elapsedMilliseconds} ms');
    expect(r['ok'], isFalse);
    expect(r['error'] as String, contains('timed out waiting for'),
        reason: 'the click must still fail as the worker\'s own selector timeout — '
            'a pre-check exception or the 45s "worker response timeout" means the '
            'pre-check changed the failure mode');
    expect(sw.elapsedMilliseconds, lessThan(45000),
        reason: 'the click pre-check must not add a second full wait: the command '
            'has to stay inside the 45s test-side read budget');
    // A missing selector makes page.click wait its own 30s OP_TIMEOUT_SEC before
    // failing, so this test needs a longer budget than the 30s default (the 45s
    // assertion above is about the COMMAND, not about this test's own limit).
  }, timeout: const Timeout(Duration(seconds: 120)));

  test('browser_worker: an ordinary in-place click pays no extra wait', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // The element carries no new-window target, so the pre-click check judges it
    // in-place and this click keeps the ordinary NEW_PAGE_WAIT_SEC = 1s bound. The
    // assertion is the wall clock of the whole command: raising the ordinary bound
    // to 5s must make this fail (mutation), which is what keeps the higher cost off
    // the highest-frequency operation.
    final srv = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final base = 'http://127.0.0.1:${srv.port}';
    srv.listen((req) {
      final body = req.uri.path == '/next'
          ? '<html><body><h1>NEXT</h1></body></html>'
          : "<html><body><h1>HOME</h1><a id='p' href='/next'>in-place link</a></body></html>";
      req.response
        ..statusCode = 200
        ..headers.contentType = ContentType.html
        ..write(body)
        ..close();
    });
    try {
      final r0 = jsonDecode(await send({'cmd': 'navigate', 'url': '$base/'}));
      debugPrint('[OBS] navigate -> ${jsonEncode(r0)}');
      expect(r0['ok'], isTrue);

      final sw = Stopwatch()..start();
      final r = jsonDecode(await send({'cmd': 'click', 'selector': '#p'}));
      sw.stop();
      debugPrint('[OBS] in-place click -> ${jsonEncode(r)} in ${sw.elapsedMilliseconds} ms');
      expect(r['ok'], isTrue);
      expect((r['snapshot'] as String).contains('NEXT'), isTrue,
          reason: 'the in-place click must still navigate and snapshot the new page');
      expect(sw.elapsedMilliseconds, lessThan(3000),
          reason: 'an in-place click must keep today\'s ordinary 1s window '
              '(mutation: raising NEW_PAGE_WAIT_SEC to 5 makes this fail)');
    } finally {
      await srv.close(force: true);
    }
  });

  test('browser_worker: a named-target link also gets the longer bound and is followed', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // target="_blank" is not the only new-window target: a NAMED target opens (or
    // reuses) another page. The pre-click check must judge it as opening a new page
    // rather than falling back to the ordinary bound.
    final srv = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final base = 'http://127.0.0.1:${srv.port}';
    srv.listen((req) {
      final body = req.uri.path == '/landing'
          ? "<html><body><h1>LANDING</h1><p>named target content</p></body></html>"
          : "<html><body><h1>Results</h1>"
              "<a id='n' target='landing' href='/landing'>named target link</a>"
              '</body></html>';
      req.response
        ..statusCode = 200
        ..headers.contentType = ContentType.html
        ..write(body)
        ..close();
    });
    try {
      final r0 = jsonDecode(await send({'cmd': 'navigate', 'url': '$base/'}));
      debugPrint('[OBS] navigate -> ${jsonEncode(r0)}');
      expect(r0['ok'], isTrue);

      final r = jsonDecode(await send({'cmd': 'click', 'selector': '#n'}));
      debugPrint('[OBS] named-target click -> ${jsonEncode(r)}');
      expect(r['ok'], isTrue);
      expect((r['snapshot'] as String? ?? '').contains('LANDING'), isTrue,
          reason: 'a named-target click opens a new page and must be followed');
      await Future<void>.delayed(const Duration(milliseconds: 300));
      for (final rec in records) {
        debugPrint('[OBS] record -> ${jsonEncode(rec)}');
      }
      final clickRec = records.where((e) => e['tool'] == 'click').firstOrNull;
      expect(clickRec, isNotNull, reason: 'expected a click browser-record');
      if (clickRec != null) {
        expect(clickRec['adopted_tabs'] as int, greaterThan(0),
            reason: 'the named-target click must have FOLLOWED the opened page');
      }
    } finally {
      await srv.close(force: true);
    }
  });

  test('browser_worker: a judged new-tab click that opens nothing is recorded, not failed, and the flag never sticks',
      () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // The element DECLARES a new-window target but its handler cancels the default
    // action and opens nothing: the pre-click check expects a page, this click's
    // bound expires, and the click must still succeed. Three things are pinned:
    //   ① the response is a success (an unfulfilled expectation is NOT a failure),
    //   ② the flag is on the stderr record and NOT in the model-visible response,
    //   ③ it does not stick: the next click in the SAME worker process must report
    //      false. Without ③ a single unfulfilled click would leave `true` on every
    //      later record of this long-lived process.
    final srv = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final base = 'http://127.0.0.1:${srv.port}';
    srv.listen((req) {
      final path = req.uri.path;
      final body = path == '/next'
          ? '<html><body><h1>NEXT</h1></body></html>'
          : path == '/landing'
              ? '<html><body><h1>LANDING</h1></body></html>'
              : "<html><body><h1>Quiet</h1>"
                  "<a id='q' target=_blank href='/landing' "
                  "onclick=\"event.preventDefault();\">no popup</a>"
                  "<a id='p' href='/next'>plain link</a></body></html>";
      req.response
        ..statusCode = 200
        ..headers.contentType = ContentType.html
        ..write(body)
        ..close();
    });
    try {
      final r0 = jsonDecode(await send({'cmd': 'navigate', 'url': '$base/'}));
      debugPrint('[OBS] navigate -> ${jsonEncode(r0)}');
      expect(r0['ok'], isTrue);

      final sw = Stopwatch()..start();
      final r = jsonDecode(await send({'cmd': 'click', 'selector': '#q'}));
      sw.stop();
      debugPrint('[OBS] judged-new-tab click that opens nothing -> ${jsonEncode(r)} '
          'in ${sw.elapsedMilliseconds} ms');
      // ① still a success, and the model-visible response carries no such key.
      expect(r['ok'], isTrue,
          reason: 'a new tab that never appears must not turn the click into a failure');
      expect(r.containsKey('expected_new_tab_unfulfilled'), isFalse,
          reason: 'the flag is an observability value: it must never reach the '
              'model-visible response');
      await Future<void>.delayed(const Duration(milliseconds: 300));
      for (final rec in records) {
        debugPrint('[OBS] record -> ${jsonEncode(rec)}');
      }
      final firstClick = records.where((e) => e['tool'] == 'click').firstOrNull;
      expect(firstClick, isNotNull, reason: 'expected a click browser-record');
      if (firstClick != null) {
        // ② recorded on the observability channel only.
        expect(firstClick['expected_new_tab_unfulfilled'], isTrue,
            reason: 'a judged new-tab click whose page never registered must be '
                'recorded as expected-but-not-observed');
      }

      // ③ same process, next call: the flag must be back to false.
      final r2 = jsonDecode(await send({'cmd': 'click', 'selector': '#p'}));
      debugPrint('[OBS] following in-place click -> ${jsonEncode(r2)}');
      expect(r2['ok'], isTrue);
      await Future<void>.delayed(const Duration(milliseconds: 300));
      final clicks = records.where((e) => e['tool'] == 'click').toList();
      debugPrint('[OBS] click records so far: ${clicks.length}');
      for (final rec in clicks) {
        debugPrint('[OBS] click record -> ${jsonEncode(rec)}');
      }
      expect(clicks.length, greaterThanOrEqualTo(2));
      expect(clicks.last['expected_new_tab_unfulfilled'], isFalse,
          reason: 'the flag must be decided per call — if the worker forgets to '
              'reset it, every later record in this process keeps reporting true');
    } finally {
      await srv.close(force: true);
    }
  });

  test('browser_worker: a page opening 3s after the click is still inside the bound and followed',
      () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // Task 5.1 — the measured lower edge for NEW_TAB_WAIT_SEC = 5.0s. Same page as
    // the 1.5s case, with the popup 3s after the click: still inside the bound, so
    // the click must follow it. This is the evidence Open Question 1 asks for
    // ("how much headroom does 5s actually have?"), instead of an unmeasured claim.
    const resultsPage = "<html><body><h1>Results</h1>"
        "<a id='slow3' target=_blank href='/landing' "
        "onclick=\"event.preventDefault();setTimeout(function(){window.open('/landing');},3000);\">"
        'slow-3s result link</a></body></html>';
    final srv = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final base = 'http://127.0.0.1:${srv.port}';
    srv.listen((req) {
      final body = req.uri.path == '/landing'
          ? "<html><body><h1>LANDING</h1><p>3s landing content</p></body></html>"
          : resultsPage;
      req.response
        ..statusCode = 200
        ..headers.contentType = ContentType.html
        ..write(body)
        ..close();
    });
    try {
      final r0 = jsonDecode(await send({'cmd': 'navigate', 'url': '$base/'}));
      debugPrint('[OBS] navigate -> ${jsonEncode(r0)}');
      expect(r0['ok'], isTrue);

      final sw = Stopwatch()..start();
      final r = jsonDecode(await send({'cmd': 'click', 'selector': '#slow3'}));
      sw.stop();
      debugPrint('[OBS] 3s-late new tab -> ${jsonEncode(r)} in ${sw.elapsedMilliseconds} ms');
      expect(r['ok'], isTrue);
      expect((r['snapshot'] as String? ?? '').contains('LANDING'), isTrue,
          reason: 'a new page 3s after the click is still inside the 5s bound and '
              'must be followed');
      // Also record how much of the bound was actually used — the number that gives
      // the 5s choice its measured lower edge.
      expect(sw.elapsedMilliseconds, lessThan(5000),
          reason: 'following must happen as soon as the page appears, not by '
              'waiting the bound out');
      await Future<void>.delayed(const Duration(milliseconds: 300));
      final clickRec = records.where((e) => e['tool'] == 'click').firstOrNull;
      expect(clickRec, isNotNull, reason: 'expected a click browser-record');
      if (clickRec != null) {
        expect(clickRec['adopted_tabs'] as int, greaterThan(0));
        debugPrint('[OBS] 3s-case record -> ${jsonEncode(clickRec)}');
      }
    } finally {
      await srv.close(force: true);
    }
  }, timeout: const Timeout(Duration(seconds: 60)));

  test('browser_worker: download is denied (no file persists)', () async {
    if (unavailable) {
      markTestSkipped('python/browser_worker.py unavailable');
      return;
    }
    // A page with a real <a download> link -> clicking it fires the download
    // event; the worker's _on_download cancels it and increments download_denied.
    const dl = "<body><a id='d' download href='data:text/plain,hello'>dl</a></body>";
    final url = 'data:text/html,${Uri.encodeComponent(dl)}';

    var r = jsonDecode(await send({'cmd': 'navigate', 'url': url}));
    expect(r['ok'], isTrue);
    r = jsonDecode(await send({'cmd': 'click', 'selector': '#d'}));
    debugPrint('[OBS] download click -> ${jsonEncode(r)}');
    expect(r['ok'], isTrue);

    await Future<void>.delayed(const Duration(milliseconds: 300));
    debugPrint('[OBS] browser-record lines received: ${records.length}');
    for (final rec in records) {
      debugPrint('[OBS] record -> ${jsonEncode(rec)}');
    }
    final clickRec = records.where((e) => e['tool'] == 'click').firstOrNull;
    expect(clickRec, isNotNull, reason: 'expected a click browser-record');
    if (clickRec != null) {
      expect(clickRec['download_denied'] as int, greaterThan(0),
          reason: 'the download must be denied (cancelled, no file persisted)');
    }
  });

  test('browser_worker: no bring-to-front on either side (stay-hidden)', () {
    // `raise_count` is vacuous -- the worker has no writer for it, so it reads 0
    // no matter what the code does (task 7.8 already recorded this). The
    // ENFORCEABLE stay-hidden guard is therefore a source scan, and it must cover
    // BOTH sides: task 12.13 added a window-placement path in the worker AND a
    // window-rect lookup in the C++ sidecar, either of which could raise a window.
    final py = File('scripts/browser_worker.py').readAsStringSync();
    expect(py.contains('.bring_to_front('), isFalse,
        reason: 'stay-hidden: the worker must never raise a window');

    const raiseApis = [
      'SetForegroundWindow',
      'BringWindowToTop',
      'SetActiveWindow',
      'AttachThreadInput',
      'ShowWindow',
      'SetWindowPos',
    ];
    final scanned = <String>[];
    for (final f in Directory('sidecar/src').listSync().whereType<File>()) {
      if (!f.path.endsWith('.cpp') && !f.path.endsWith('.h')) continue;
      final text = f.readAsStringSync();
      scanned.add(f.path);
      for (final api in raiseApis) {
        expect(text.contains(api), isFalse,
            reason: 'stay-hidden: ${f.path} must not call $api (bring-to-front)');
      }
    }
    debugPrint('[OBS] bring-to-front source scan covered ${scanned.length} files: $scanned');
    expect(scanned, isNotEmpty,
        reason: 'the sidecar source scan must actually scan files, not pass vacuously');
  });

  test('browser_worker: BrowserHost.launch is headless (launch-scope assertion)', () {
    // change browser-headless-panel D1: the worker's browser launch must be
    // headless=True. The assertion is scoped to the `BrowserHost.launch` method
    // body on purpose — the availability probe branch ALSO contains headless=True,
    // so a whole-file substring check would stay green even if the real launch
    // flipped back to headless=False. Flipping `launch` to False must turn THIS
    // test red (red-check exercised by temporarily flipping it during apply).
    final py = File('scripts/browser_worker.py').readAsStringSync();
    final start = py.indexOf('    def launch(self)');
    expect(start, greaterThanOrEqualTo(0),
        reason: 'BrowserHost.launch must exist in scripts/browser_worker.py');
    final nextMember = py.indexOf('\n    def ', start + 1);
    final body = py.substring(start, nextMember < 0 ? py.length : nextMember);
    debugPrint('[OBS] BrowserHost.launch scope (${body.split('\n').length} lines):');
    debugPrint(body);
    expect(body.contains('headless=True'), isTrue,
        reason: 'BrowserHost.launch must launch with headless=True (no OS window)');
    expect(body.contains('headless=False'), isFalse,
        reason: 'BrowserHost.launch must not launch headed (an OS window would '
            'come back and dissolve the structural stay-hidden guarantee)');
    expect(RegExp(r'chromium\.launch\([^)]*headless=True').hasMatch(body), isTrue,
        reason: 'headless=True must be an argument of the chromium.launch() call, '
            'not merely mentioned in the method body');

    // spec delta（browser-tool）Scenario「Headless browser exposes no OS window」：
    // 被 REMOVED 的放置族必须**真的不在**源码里（不是“没被调用”而已）。这些名字
    // 一旦被谁搬回来，无窗口的结构性保证就出现了一个可回退的口子。
    for (final gone in const [
      'compute_window_bounds',
      'real_window_rect',
      'reconcile_window_bounds',
      '_placement_launch_args',
      '_recheck_window_bounds',
      '_APP_RECT',
      'app-rect',
    ]) {
      expect(py.contains(gone), isFalse,
          reason: 'spec delta REMOVED 的放置族残留：$gone（headless 化要求整族删除）');
    }
    debugPrint('[OBS] placement-family absence scan: 7 names checked');
  });
}

String? _probePython() {
  for (final p in ['python', 'python3']) {
    try {
      final res = Process.runSync(p, ['--version']);
      if (res.exitCode == 0) return p;
    } catch (_) {}
  }
  return null;
}

File? _resolveScript() {
  final f = File('scripts/browser_worker.py');
  return f.existsSync() ? f : null;
}
