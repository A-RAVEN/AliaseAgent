import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/reference_preview.dart';
import 'package:alias_agent/models/message.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'helpers/group_core_harness.dart';

void main() {
  late GroupCoreHarness harness;
  late Directory workspace;

  setUp(() async {
    harness = await GroupCoreHarness.start();
    workspace = Directory(p.join(harness.root.path, '会话 工作区'))..createSync();
  });
  tearDown(() => harness.stop());

  Future<Map<String, dynamic>> preview(
    Message message,
    String target, {
    String? member,
    String? session,
  }) async {
    final response = await harness.ws.request('reference.preview', {
      'sessionId': session ?? message.sessionId,
      'seq': message.seq,
      'target': target,
      'memberId': ?member,
    });
    final result = response['result'] as Map?;
    final content = result?['content'] as String?;
    print(
      '[OBS] seq=${message.seq} member=$member target=$target '
      'result=${result == null ? response['error'] : {...result, 'content': content != null && content.length > 120 ? '${content.substring(0, 120)}… (${content.length} chars)' : content}}',
    );
    return response;
  }

  Matcher errorContaining(String text) => containsPair(
    'error',
    allOf(
      containsPair('code', -32602),
      containsPair('message', contains(text)),
    ),
  );

  test('inherited workspace, named UTF-8 and bare Windows paths', () async {
    final parent = await harness.core.sessionRepo.create(
      workspace: workspace.path,
    );
    final session = await harness.core.sessionRepo.create(
      parentSessionId: parent.id,
    );
    final dir = Directory(p.join(workspace.path, '资料'))..createSync();
    final named = File(p.join(dir.path, '中文 & 空格.md'))
      ..writeAsStringSync('# 标题');
    final bare = File(p.join(dir.path, 'a&b.dart'))
      ..writeAsStringSync('void main() {}');
    final path = '${bare.path}:2';
    final message = await harness.core.messageRepo.insert(
      sessionId: session.id,
      role: 'assistant',
      content: '报告 [摘要](<资料/中文 & 空格.md#L3>)',
      displayPartsJson: jsonEncode([
        {'kind': 'text', 'text': '**源码** $path。'},
        {'kind': 'text', 'text': '源码 ${path.replaceAll('\\', '/')}。'},
      ]),
    );
    final namedResult =
        (await preview(message, Uri.encodeFull('资料/中文 & 空格.md#L3')))['result']
            as Map;
    expect(namedResult, containsPair('path', named.resolveSymbolicLinksSync()));
    expect(namedResult, containsPair('content', '# 标题'));
    expect(namedResult, containsPair('kind', 'markdown'));
    expect(namedResult, containsPair('line', 3));
    for (final target in {path, path.replaceAll('\\', '/')}) {
      final outcome = await preview(message, Uri.encodeFull(target));
      expect(outcome['result'], containsPair('kind', 'code'));
      expect(outcome['result'], containsPair('line', 2));
    }
    expect(
      await preview(message, path, session: parent.id),
      errorContaining('当前消息'),
    );
    expect(await preview(message, './资料/a&b.dart:1'), errorContaining('当前消息'));
  });

  test(
    'visible group rows, exact references and controlled attachments',
    () async {
      final created = await harness.createGroup(workspace: workspace.path);
      final id = created['result']['group']['id'] as String;
      final a =
          (await harness.addMember(id, '甲'))['result']['member']['id']
              as String;
      final b =
          (await harness.addMember(id, '乙'))['result']['member']['id']
              as String;
      final attachments = Directory(harness.core.attachmentsDir)..createSync();
      final bound = File(p.join(attachments.path, 'bound.txt'))
        ..writeAsStringSync('bound');
      final unbound = File(p.join(attachments.path, 'unbound.txt'))
        ..writeAsStringSync('unbound');
      final secret = File(p.join(harness.root.path, 'outside.txt'))
        ..writeAsStringSync('secret');
      final alias = p.join(workspace.path, 'linked');
      if (Platform.isWindows) {
        final junction = await Process.run('cmd.exe', [
          '/d',
          '/c',
          'mklink',
          '/J',
          alias,
          harness.root.path,
        ]);
        print('[OBS] junction: ${junction.stdout}${junction.stderr}');
        expect(junction.exitCode, 0);
        addTearDown(() => Link(alias).deleteSync());
      } else {
        Link(alias).createSync(harness.root.path);
        addTearDown(() => Link(alias).deleteSync());
      }
      final public = await harness.core.messageRepo.insert(
        sessionId: id,
        role: 'user',
        content:
            '[绑定](<${bound.path}>) [其他](<${unbound.path}>) [外部](../outside.txt) '
            '[外部别名](./linked/outside.txt)',
        attachments: [bound.path, secret.path],
      );
      expect(
        (await preview(public, bound.path))['result'],
        containsPair('content', 'bound'),
      );
      expect(
        await preview(public, bound.path, member: a),
        errorContaining('当前消息'),
      );
      expect(await preview(public, unbound.path), errorContaining('范围之外'));
      expect(await preview(public, '../outside.txt'), errorContaining('范围之外'));
      expect(
        await preview(public, './linked/outside.txt'),
        errorContaining('范围之外'),
      );

      final private = await harness.core.messageRepo.insert(
        sessionId: id,
        role: 'assistant',
        author: a,
        visibility: Message.visibilityPrivateToAuthor,
        content: '[绑定](<${bound.path}>)',
        attachments: [bound.path],
      );
      expect(await preview(private, bound.path), errorContaining('当前消息'));
      expect(
        await preview(private, bound.path, member: b),
        errorContaining('当前消息'),
      );
      expect(
        (await preview(private, bound.path, member: a))['result'],
        containsPair('content', 'bound'),
      );
    },
  );

  test('missing files, extensions, invalid UTF-8 and UTF-8 clipping', () async {
    final session = await harness.core.sessionRepo.create(
      workspace: workspace.path,
    );
    File(p.join(workspace.path, 'unsupported.png')).writeAsStringSync('text');
    File(p.join(workspace.path, 'bad.txt')).writeAsBytesSync([255]);
    final handle = File(
      p.join(workspace.path, 'large.html'),
    ).openSync(mode: FileMode.write);
    handle.writeFromSync(List.filled(referencePreviewLimit - 1, 65));
    handle.writeStringSync('文');
    handle.closeSync();
    final message = await harness.core.messageRepo.insert(
      sessionId: session.id,
      role: 'user',
      content:
          './missing.txt ./unsupported.png ./bad.txt ./large.html `./code.txt` ./prefix.txt.extra',
    );
    expect(await preview(message, './missing.txt'), errorContaining('文件不存在'));
    expect(
      await preview(message, './unsupported.png'),
      errorContaining('文件类型'),
    );
    expect(await preview(message, './bad.txt'), errorContaining('UTF-8'));
    expect(await preview(message, './code.txt'), errorContaining('当前消息'));
    expect(await preview(message, './prefix.txt'), errorContaining('当前消息'));
    final result = (await preview(message, './large.html'))['result'] as Map;
    expect(result, containsPair('kind', 'html'));
    expect(result, containsPair('truncated', true));
    expect((result['content'] as String).length, referencePreviewLimit - 1);
  });
}
