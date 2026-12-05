// `attachment.read` 的工具图片受控分支（change `improve-chat-tool-experience` 3.3）。
//
// 覆盖（任务 3.3 的图片部分）：
//   ① 单聊：工作区内 `read_image` 产出的 `image.path` 可按会话 + 活动读取；
//   ② 群聊：成员私有活动必须带**真实 member id**（`messages.author` 存的是稳定 id，
//      不是显示名），缺 / 错 memberId 都拒绝；
//   ③ 归属会话：同一个 toolCallId 拿到别的会话查不到；
//   ④ 错误工具：只有 `read_image` 的 `image` 可预览，别的工具带着 image 也拒绝；
//   ⑤ 路径边界：工作区 / 受控附件目录之外（含 `..` 与符号链接逃逸）拒绝；
//   ⑥ 失效文件与单张大小上限；
//   ⑦ 原 `attachment.read{path}` 语义不变。
//
// 图片记录**只由** `Agent._deliverToolResult` 从工具结果 `result['image']` 写入，
// 而 C++ `tools::read_image` 是唯一会带 `image` 键的工具结果；本文件的“错误工具”
// 用例证明读取层不信任这种记录，即使数据库里出现了也不放行。
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/image_budget.dart';

import 'helpers/group_core_harness.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 一张只够判"是 PNG + 宽高"的最小字节串（probeImageBytes 只看文件头/IHDR）。
Uint8List _tinyPng({int width = 2, int height = 3}) {
  final bytes = BytesBuilder();
  bytes.add(<int>[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
  bytes.add(<int>[0, 0, 0, 13]);
  bytes.add(ascii.encode('IHDR'));
  bytes.add(<int>[
    (width >> 24) & 0xFF,
    (width >> 16) & 0xFF,
    (width >> 8) & 0xFF,
    width & 0xFF,
    (height >> 24) & 0xFF,
    (height >> 16) & 0xFF,
    (height >> 8) & 0xFF,
    height & 0xFF,
    8,
    6,
    0,
    0,
    0,
  ]);
  return bytes.toBytes();
}

/// 按产品实际落库形状写一条工具活动（`ToolCallActivity.toJson` 的字段名）。
Future<Message> _insertActivity(
  GroupCoreHarness harness,
  String sessionId, {
  required String id,
  required String toolName,
  required String imagePath,
  bool withImage = true,
  bool includeName = true,
  bool includeToolName = true,
  String? author,
  String visibility = Message.visibilityPublic,
}) {
  return harness.core.messageRepo.insert(
    sessionId: sessionId,
    role: 'assistant',
    content: '',
    toolCallsJson: jsonEncode([
      {
        'id': id,
        if (includeName) 'name': toolName,
        if (includeToolName) 'toolName': toolName,
        'input': <String, dynamic>{'path': imagePath},
        'status': 'done',
        'result': '工具结果',
        if (withImage) 'image': <String, dynamic>{'path': imagePath},
      },
    ]),
    author: author,
    visibility: visibility,
  );
}

Future<String> _createSingle(GroupCoreHarness harness, String workspace) async {
  final created = await harness.ws.request('session.create', {
    'agentType': 'general',
    'workspace': workspace,
  });
  expect(created['error'], isNull, reason: 'session.create 失败：$created');
  return ((created['result'] as Map)['session'] as Map)['id'] as String;
}

Future<String> _createGroup(GroupCoreHarness harness, String workspace) async {
  final created = await harness.createGroup(title: '图片群', workspace: workspace);
  expect(created['error'], isNull, reason: 'group.create 失败：$created');
  return ((created['result'] as Map)['group'] as Map)['id'] as String;
}

Future<String> _addMember(
    GroupCoreHarness harness, String groupId, String name) async {
  final added = await harness.addMember(groupId, name);
  expect(added['error'], isNull, reason: 'group.member.add 失败：$added');
  final member = (added['result'] as Map)['member'] as Map;
  _obs('成员「$name」', {'id': member['id'], 'name': member['name']});
  return member['id'] as String;
}

Map<String, dynamic> _errorOf(Map<String, dynamic> response) {
  final error = response['error'];
  expect(error, isNotNull, reason: '期望可归因错误，实际收到：$response');
  return Map<String, dynamic>.from(error as Map);
}

void _expectError(Map<String, dynamic> response, String needle) {
  final error = _errorOf(response);
  _obs('错误响应', error);
  expect(error['code'], -32602);
  expect('${error['message']}', contains(needle));
}

void main() {
  late GroupCoreHarness harness;
  late Directory workspace;

  setUp(() async {
    harness = await GroupCoreHarness.start();
    workspace = Directory(p.join(harness.root.path, 'workspace'))
      ..createSync(recursive: true);
  });

  tearDown(() async {
    await harness.stop();
  });

  test('单聊：工作区内 read_image 结果可按会话 + 活动读取（旧记录只有 name 也行）',
      () async {
    final sessionId = await _createSingle(harness, workspace.path);
    final png = _tinyPng(width: 5, height: 6);
    final imagePath = p.join(workspace.path, 'single.png');
    File(imagePath).writeAsBytesSync(png);
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-single',
      toolName: 'read_image',
      imagePath: imagePath,
    );

    final read = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-single',
    });
    _obs('单聊读取响应 keys', (read['result'] as Map).keys.toList());
    final result = read['result'] as Map;
    expect(result['mediaType'], 'image/png');
    expect(result['width'], 5);
    expect(result['height'], 6);
    expect(result['bytes'], png.length);
    expect(result.containsKey('path'), isFalse,
        reason: '受控读取不把磁盘路径回给页面');
    // 成功载荷（含 base64 本体）里不得混入源的磁盘路径/文件名；base64 必须就是原图字节。
    expect(jsonEncode(result), isNot(contains('single.png')),
        reason: '成功响应不得泄露磁盘路径');
    expect(base64Decode(result['base64'] as String), png,
        reason: 'base64 是原图字节，不是带路径的包装');

    // 单聊行没有 author：请求带 memberId 不能冒充成员活动。
    final mixedMember = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-single',
      'memberId': 'm1',
    });
    _expectError(mixedMember, '不属于');

    // 旧记录可能只有 `name`（模型调用）或只有 `toolName`（活动结果）：两者都要认。
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-old-name-only',
      toolName: 'read_image',
      imagePath: imagePath,
      includeToolName: false,
    );
    final legacyNameOnly = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-old-name-only',
    });
    _obs('旧记录（只有 name）读取 keys',
        (legacyNameOnly['result'] as Map).keys.toList());
    expect(base64Decode((legacyNameOnly['result'] as Map)['base64'] as String),
        png);

    await _insertActivity(
      harness,
      sessionId,
      id: 'call-old-toolname-only',
      toolName: 'read_image',
      imagePath: imagePath,
      includeName: false,
    );
    final legacyToolNameOnly = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-old-toolname-only',
    });
    _obs('旧记录（只有 toolName）读取 keys',
        (legacyToolNameOnly['result'] as Map).keys.toList());
    expect(
        base64Decode(
            (legacyToolNameOnly['result'] as Map)['base64'] as String),
        png);

    // 子 Agent 运行记录不持久化工作区（继承父上下文）：边界要沿 parentSessionId 找。
    final child = await harness.core.sessionRepo.create(
      title: '子运行（图片归属）',
      agentType: 'general',
      parentSessionId: sessionId,
    );
    await _insertActivity(
      harness,
      child.id,
      id: 'call-child',
      toolName: 'read_image',
      imagePath: imagePath,
    );
    final childRead = await harness.ws.request('attachment.read', {
      'sessionId': child.id,
      'toolCallId': 'call-child',
    });
    _obs('子会话继承父工作区读取 keys',
        (childRead['result'] as Map).keys.toList());
    expect(base64Decode((childRead['result'] as Map)['base64'] as String), png);
  });

  test('群聊：成员私有图片必须带真实 author（member id），缺 / 错 member 都拒绝',
      () async {
    final groupId = await _createGroup(harness, workspace.path);
    final jiaId = await _addMember(harness, groupId, '甲');
    final yiId = await _addMember(harness, groupId, '乙');
    expect(jiaId, isNot(yiId));

    final png = _tinyPng(width: 7, height: 8);
    final imagePath = p.join(workspace.path, 'group.png');
    File(imagePath).writeAsBytesSync(png);
    // 有效的群成员行必须是 private-to-author：工具证据只对作者本人可见。
    final inserted = await _insertActivity(
      harness,
      groupId,
      id: 'call-group',
      toolName: 'read_image',
      imagePath: imagePath,
      author: jiaId,
      visibility: Message.visibilityPrivateToAuthor,
    );
    // 从 DB 回读，而不是只信 insert 的入参：证明落库的 valid group row 真是私有行。
    final privateRow = (await harness.core.messageRepo.queryBySession(groupId))
        .firstWhere((row) => row.id == inserted.id);
    _obs('群私有行（DB 回读）', {
      'author': privateRow.author,
      'visibility': privateRow.visibility,
    });
    expect(privateRow.author, jiaId);
    expect(privateRow.visibility, Message.visibilityPrivateToAuthor,
        reason: '有效的群成员工具行必须是 private-to-author');

    final ok = await harness.ws.request('attachment.read', {
      'sessionId': groupId,
      'toolCallId': 'call-group',
      'memberId': jiaId,
    });
    _obs('群成员自身读取 keys', (ok['result'] as Map).keys.toList());
    final okResult = ok['result'] as Map;
    expect(base64Decode(okResult['base64'] as String), png);
    expect(okResult.containsKey('path'), isFalse,
        reason: '成功载荷不把成员私有图片的磁盘路径回给页面');
    expect(jsonEncode(okResult), isNot(contains('group.png')),
        reason: '成功载荷不得泄露成员私有图片路径');

    // 缺 memberId：群会话直接拒绝（不能靠猜 toolCallId 读群内私有行）。
    final missingMember = await harness.ws.request('attachment.read', {
      'sessionId': groupId,
      'toolCallId': 'call-group',
    });
    _expectError(missingMember, 'memberId');

    // 错 memberId：不能读别的成员的私有图片。
    final otherMember = await harness.ws.request('attachment.read', {
      'sessionId': groupId,
      'toolCallId': 'call-group',
      'memberId': yiId,
    });
    _expectError(otherMember, '不属于');

    // 归属会话：同一 toolCallId 在另一个会话里查不到（不跨会话泄漏）。
    final otherSessionId = await _createSingle(harness, workspace.path);
    final crossSession = await harness.ws.request('attachment.read', {
      'sessionId': otherSessionId,
      'toolCallId': 'call-group',
      'memberId': jiaId,
    });
    _expectError(crossSession, '找不到工具活动');
  });

  test('错误工具 / 无图片记录 / 未知活动：只认 read_image 的受控结果', () async {
    final sessionId = await _createSingle(harness, workspace.path);
    final imagePath = p.join(workspace.path, 'tool.png');
    File(imagePath).writeAsBytesSync(_tinyPng());

    // read_file 即使被写入了 image 记录，也不能当图片预览。
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-wrong-tool',
      toolName: 'read_file',
      imagePath: imagePath,
    );
    final wrongTool = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-wrong-tool',
    });
    _expectError(wrongTool, '不是 read_image');

    // read_image 但没有保存 image 结果：可归因"没有保存图片结果"。
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-no-image',
      toolName: 'read_image',
      imagePath: imagePath,
      withImage: false,
    );
    final noImage = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-no-image',
    });
    _expectError(noImage, '没有保存图片结果');

    final unknown = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-unknown',
    });
    _expectError(unknown, '找不到工具活动');
  });

  test('路径边界：工作区 / 附件目录之外、.. 穿越与符号链接逃逸都拒绝', () async {
    final sessionId = await _createSingle(harness, workspace.path);
    final png = _tinyPng();
    final outsidePath = p.join(harness.root.path, 'outside.png');
    File(outsidePath).writeAsBytesSync(png);

    await _insertActivity(
      harness,
      sessionId,
      id: 'call-outside',
      toolName: 'read_image',
      imagePath: outsidePath,
    );
    final outside = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-outside',
    });
    _expectError(outside, '工作区或受控附件目录');

    // `..` 穿越：规范化后指向工作区外的同一个文件。
    final sub = Directory(p.join(workspace.path, 'sub'))..createSync();
    final traversal = p.join(sub.path, '..', '..', 'outside.png');
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-traversal',
      toolName: 'read_image',
      imagePath: traversal,
    );
    final traversalRead = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-traversal',
    });
    _expectError(traversalRead, '工作区或受控附件目录');

    // 符号链接：链接留在工作区内，真实目标在工作区外 —— 必须按解析后的目标拒绝。
    final linkPath = p.join(workspace.path, 'escape.png');
    var symlinkCovered = false;
    try {
      Link(linkPath).createSync(outsidePath);
      symlinkCovered = true;
    } on FileSystemException catch (e) {
      _obs('符号链接逃逸用例跳过',
          '当前环境不能创建符号链接（$e）；直接外部路径与 .. 穿越已覆盖');
    }
    if (symlinkCovered) {
      await _insertActivity(
        harness,
        sessionId,
        id: 'call-symlink',
        toolName: 'read_image',
        imagePath: linkPath,
      );
      final symlink = await harness.ws.request('attachment.read', {
        'sessionId': sessionId,
        'toolCallId': 'call-symlink',
      });
      _expectError(symlink, '工作区或受控附件目录');
      _obs('符号链接逃逸', '已解析真实目标并拒绝');
    }

    // 受控附件目录内是允许的根（原 attachment.read 的上传图同样落在这里）。
    Directory(harness.core.attachmentsDir).createSync(recursive: true);
    final attachedPath = p.join(harness.core.attachmentsDir, 'attached.png');
    File(attachedPath).writeAsBytesSync(png);
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-attachment',
      toolName: 'read_image',
      imagePath: attachedPath,
    );
    final attached = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-attachment',
    });
    _obs('附件目录内的工具图片 keys', (attached['result'] as Map).keys.toList());
    expect(base64Decode((attached['result'] as Map)['base64'] as String), png);

    // 路径存在但不是文件（目录）也要可归因拒绝。
    final dirPath = p.join(workspace.path, 'not-a-file.png');
    Directory(dirPath).createSync();
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-directory',
      toolName: 'read_image',
      imagePath: dirPath,
    );
    final notFile = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-directory',
    });
    _expectError(notFile, '不是文件');
  });

  test('失效文件与大小限制：删除后可归因，超过单张上限不内联', () async {
    final sessionId = await _createSingle(harness, workspace.path);
    final missingPath = p.join(workspace.path, 'gone.png');
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-missing',
      toolName: 'read_image',
      imagePath: missingPath,
    );
    final missing = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-missing',
    });
    _expectError(missing, '图片已丢失');

    final hugePath = p.join(workspace.path, 'huge.png');
    final raf = File(hugePath).openSync(mode: FileMode.write);
    try {
      raf.truncateSync(kMaxImageBytes + 1);
    } finally {
      raf.closeSync();
    }
    expect(File(hugePath).lengthSync(), kMaxImageBytes + 1);
    _obs('超大文件大小', File(hugePath).lengthSync());
    await _insertActivity(
      harness,
      sessionId,
      id: 'call-huge',
      toolName: 'read_image',
      imagePath: hugePath,
    );
    final huge = await harness.ws.request('attachment.read', {
      'sessionId': sessionId,
      'toolCallId': 'call-huge',
    });
    _expectError(huge, '$kMaxImageBytes');
    _expectError(huge, '超过单张上限');
  });

  test('attachment.read{path}：原语义保持（上传后原样读回；混用参数仍 -32602）',
      () async {
    final png = _tinyPng(width: 4, height: 3);
    final uploaded = await harness.ws.request('attachment.upload', {
      'filename': 'legacy.png',
      'base64': base64Encode(png),
    });
    expect(uploaded['error'], isNull, reason: 'attachment.upload 失败：$uploaded');
    final path = (uploaded['result'] as Map)['path'] as String;
    _obs('上传路径', path);

    final read = await harness.ws.request('attachment.read', {'path': path});
    _obs('attachment.read{path} keys', (read['result'] as Map).keys.toList());
    final result = read['result'] as Map;
    expect(base64Decode(result['base64'] as String), png);
    expect(result['bytes'], png.length);
    expect(result['mediaType'], 'image/png');
    expect(result['path'], path);

    final mixed = await harness.ws.request('attachment.read', {
      'path': path,
      'sessionId': 's1',
      'toolCallId': 't1',
    });
    _expectError(mixed, '互斥');
  });
}
