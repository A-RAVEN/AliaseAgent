import 'dart:io';

import 'package:path/path.dart' as p;

import 'config_service.dart';
import 'generated_image_store.dart';
import 'runtime_paths.dart';

Iterable<String> nativeImageCandidates(
  String? thread,
  String item,
  String? member,
) sync* {
  final component = RegExp(r'^[a-zA-Z0-9_-]+$');
  if (thread == null ||
      !component.hasMatch(thread) ||
      !component.hasMatch(item)) {
    return;
  }
  final runtime = RuntimePaths.current;
  for (final home in {
    runtime.codexAccountHome,
    runtime.codexHome,
    if (member != null && component.hasMatch(member))
      p.join(runtime.dataRoot, 'external', member),
  }) {
    yield p.join(home, 'generated_images', thread, '$item.png');
  }
}

// Treat code spans and fenced examples as literal text. Angle brackets allow
// an image destination to contain spaces and nested parentheses.
final _links = RegExp(
  r'(^ {0,3}(~{3,}|`{3,})[^\n]*\n[\s\S]*?(?:^ {0,3}\2[ \t]*$|(?![\s\S])))'
  r'|(`+)[\s\S]*?\3|\\!?\['
  r'|!?\[([^\]\n]*)\]\(\s*(?:<([^>\n]+)>|((?:[^()\n]|\([^()\n]*\))+))\s*\)',
  multiLine: true,
);
final _raster = RegExp(r'\.(?:png|jpe?g|gif|webp)$', caseSensitive: false);

bool hasLocalImageLink(String text) =>
    text.contains('](') &&
    _links.allMatches(text).any((m) {
      final raw = m[5] ?? m[6];
      return raw != null && _raster.hasMatch(raw.trim());
    });

String? _imagePath(String raw, String workspace) {
  String path;
  try {
    final uri = Uri.tryParse(raw);
    if (uri?.scheme == 'file') {
      if (uri!.host.isNotEmpty && uri.host != 'localhost') return null;
      path = uri.toFilePath();
    } else {
      if (uri?.hasScheme == true && !p.isAbsolute(raw)) return null;
      path = raw.replaceAllMapped(RegExp(r'(?:%[0-9A-Fa-f]{2})+'), (encoded) {
        try {
          return Uri.decodeComponent(encoded[0]!);
        } on ArgumentError {
          return encoded[0]!;
        }
      });
    }
  } on FormatException {
    return null;
  } on UnsupportedError {
    return null;
  } on ArgumentError {
    return null;
  }
  if (!_raster.hasMatch(path) ||
      path.startsWith('//') ||
      path.startsWith(r'\\')) {
    return null;
  }
  return p.normalize(p.isAbsolute(path) ? path : p.join(workspace, path));
}

typedef ImageDelivery = ({String text, List<String> ids});

/// Snapshot the pictures the author explicitly placed in the public message.
Future<ImageDelivery> importLinkedImages(
  String text,
  String session,
  String? member, {
  String? workspace,
  List<String> attachmentIds = const [],
  Set<String>? verifiedIds,
  Map<String, String>? importedFiles,
}) async {
  if (!text.contains('](')) return (text: text, ids: attachmentIds);
  final result = StringBuffer();
  final ids = attachmentIds.toSet();
  final imported = importedFiles ?? <String, String>{};
  final store = GeneratedImageStore.current;
  var offset = 0;
  for (final match in _links.allMatches(text)) {
    final raw = match[5] ?? match[6];
    if (raw == null) continue;
    final path = _imagePath(
      raw.trim(),
      workspace ?? ConfigService.workspaceDir,
    );
    if (path == null) continue;
    try {
      var id = imported[path];
      if (id == null) {
        final bytes = await store.localImageBytes(path);
        if (verifiedIds != null &&
            !verifiedIds.contains(store.contentId(session, member, bytes))) {
          continue;
        }
        id = store.importBytes(session, member, bytes);
        imported[path] = id;
      }
      ids.add(id);
      result.write(text.substring(offset, match.start));
      result.write('![${match[4]!}](attachment:$id)');
      offset = match.end;
    } on FileSystemException {
      continue;
    } on FormatException {
      continue;
    }
  }
  result.write(text.substring(offset));
  return (text: result.toString(), ids: ids.toList());
}

/// A finalized text bubble may be split around tool calls. Snapshot each
/// visible segment as well as the canonical message without reading a file twice.
Future<({String text, List<String> ids, List<Map<String, dynamic>> parts})>
prepareImageMessage(
  String text,
  String session,
  String? member,
  List<Map<String, dynamic>> parts, {
  String? workspace,
  List<String> ids = const [],
}) async {
  final files = <String, String>{};
  final body = await importLinkedImages(
    text,
    session,
    member,
    workspace: workspace,
    attachmentIds: ids,
    importedFiles: files,
  );
  final allIds = body.ids.toSet();
  final rewritten = <Map<String, dynamic>>[];
  for (final part in parts) {
    final segment = part['text'];
    if (part['kind'] != 'text' ||
        segment is! String ||
        !segment.contains('](')) {
      rewritten.add(part);
      continue;
    }
    final placed = segment == text
        ? body
        : await importLinkedImages(
            segment,
            session,
            member,
            workspace: workspace,
            importedFiles: files,
          );
    allIds.addAll(placed.ids);
    rewritten.add({...part, 'text': placed.text});
  }
  return (text: body.text, ids: allIds.toList(), parts: rewritten);
}
