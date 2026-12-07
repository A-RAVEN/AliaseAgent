import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:markdown/markdown.dart' as md;
import 'package:path/path.dart' as p;

import '../models/message.dart';
import 'json_rpc.dart';

const referencePreviewLimit = 2 * 1024 * 1024;
Never _fail(String message) =>
    throw JsonRpcException(JsonRpcErrorCode.invalidParams, message);

String _decode(String value) {
  try {
    return Uri.decodeComponent(value);
  } on FormatException {
    return value;
  } on ArgumentError {
    return value;
  }
}

bool messageReferencesFile(Message message, String target) {
  final bodies = [message.content];
  if (message.displayPartsJson case final String json) {
    try {
      final parts = jsonDecode(json);
      if (parts is List) {
        for (final part in parts.whereType<Map>()) {
          if (part['kind'] == 'text' && part['text'] is String) {
            bodies.add(part['text']);
          }
        }
      }
    } on FormatException {
      // An older or malformed display projection does not replace the body.
    }
  }
  final decoded = _decode(target);
  final candidates = {target, decoded, Uri.encodeFull(decoded)};
  final literal = RegExp(
    '(?:^|[^\\p{L}\\p{N}_:/\\\\.&%~-])'
    '(?:${candidates.map(RegExp.escape).join('|')})'
    '(?=\$|\\.(?![\\p{L}\\p{N}_./\\\\%-])|[\\s,;!?，。；！？、)）】])',
    unicode: true,
  );
  bool matches(md.Node node) {
    if (node is md.Text) return literal.hasMatch(node.text);
    if (node is! md.Element || {'code', 'pre', 'img'}.contains(node.tag))
      return false;
    if (node.tag == 'a') {
      final href = node.attributes['href'];
      return href != null && _decode(href) == decoded;
    }
    return node.children?.any(matches) ?? false;
  }

  return bodies.any(
    (text) => md.Document(
      encodeHtml: false,
    ).parseLines(const LineSplitter().convert(text)).any(matches),
  );
}

String _real(String raw) {
  final path = File(raw).resolveSymbolicLinksSync();
  return p.normalize(
    path.startsWith(r'\\?\UNC\')
        ? r'\\' + path.substring(8)
        : path.startsWith(r'\\?\')
        ? path.substring(4)
        : path,
  );
}

Future<Map<String, dynamic>> readReferenceFile(
  String target,
  String workspace,
  String attachmentsDir,
  List<String> attached,
) async {
  var path = _decode(target);
  final number = RegExp(r'(?::|#L)([1-9]\d*)$').firstMatch(path);
  final line = number == null ? null : int.tryParse(number[1]!);
  if (number != null) path = path.substring(0, number.start);
  if (path.isEmpty ||
      RegExp(r'^[/\\]{2}').hasMatch(path) ||
      RegExp(r'[\x00-\x1f]').hasMatch(path) ||
      path.replaceFirst(RegExp(r'^[A-Za-z]:[/\\]'), '').contains(':')) {
    _fail('仅支持本地文件路径');
  }
  final workspaceRoot = p.normalize(p.absolute(workspace));
  final attachmentRoot = p.normalize(p.absolute(attachmentsDir));
  final full = p.normalize(p.join(workspaceRoot, path));
  final bound =
      attached.any((a) => p.equals(p.normalize(p.absolute(a)), full)) &&
      p.isWithin(attachmentRoot, full);
  if (p.isWithin(attachmentRoot, full)
      ? !bound
      : !p.isWithin(workspaceRoot, full)) {
    _fail('文件在会话可预览范围之外');
  }
  try {
    if (await FileSystemEntity.type(full) != FileSystemEntityType.file)
      _fail('文件不存在或不是普通文件');
    final resolved = _real(full);
    final resolvedAttachmentRoot = await Directory(attachmentRoot).exists()
        ? _real(attachmentRoot)
        : null;
    final insideAttachments =
        resolvedAttachmentRoot != null &&
        p.isWithin(resolvedAttachmentRoot, resolved);
    if (insideAttachments
        ? !bound
        : (bound || !p.isWithin(_real(workspaceRoot), resolved))) {
      _fail('文件在会话可预览范围之外');
    }
    final ext = p.extension(resolved).toLowerCase();
    final kind = switch (ext) {
      '.md' || '.markdown' => 'markdown',
      '.html' || '.htm' => 'html',
      '.txt' || '.log' || '.csv' || '.tsv' || '' => 'text',
      '.dart' ||
      '.ts' ||
      '.js' ||
      '.jsx' ||
      '.tsx' ||
      '.json' ||
      '.css' ||
      '.py' ||
      '.rs' ||
      '.go' ||
      '.c' ||
      '.cc' ||
      '.h' ||
      '.cpp' ||
      '.cs' ||
      '.java' ||
      '.kt' ||
      '.sh' ||
      '.ps1' ||
      '.bat' ||
      '.yaml' ||
      '.yml' ||
      '.toml' ||
      '.xml' ||
      '.ini' ||
      '.sql' ||
      '.vue' => 'code',
      _ => _fail('暂不支持预览此文件类型'),
    };
    final handle = await File(resolved).open();
    try {
      final bytes = await handle.read(referencePreviewLimit + 1);
      final truncated = bytes.length > referencePreviewLimit;
      var end = min(bytes.length, referencePreviewLimit);
      if (truncated) {
        while (end > 0 && (bytes[end] & 0xc0) == 0x80) {
          end--;
        }
      }
      final content = utf8.decode(bytes.sublist(0, end));
      if (content.contains('\x00')) _fail('不支持二进制内容或此文本编码');
      return {
        'path': resolved,
        'kind': kind,
        'content': content,
        'line': line,
        'truncated': truncated,
      };
    } finally {
      await handle.close();
    }
  } on FormatException {
    _fail('仅支持 UTF-8 文本编码');
  } on FileSystemException {
    _fail('文件不可读取或已移动');
  }
}
