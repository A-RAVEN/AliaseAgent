part of 'headless_core.dart';

/// Expose the desktop application methods on the paired dispatcher explicitly.
extension on HeadlessCore {
  void _registerMobileMethods(Map<String, JsonRpcMethod> handlers) {
    for (final name in const [
      'session.list',
      'session.imageCapability',
      'message.query',
      'agent.cancel',
      'send.status',
      'group.list',
      'group.view',
      'group.chain',
      'group.step.retry',
      'group.step.end',
      'group.send',
      'tool.detail',
      'reference.preview',
      'generatedImage.read',
      'session.switchTemplate',
      'session.rename',
      'session.delete',
      'context.detail',
      'group.update',
      'group.delete',
      'group.member.add',
      'group.member.remove',
      'group.member.update',
      'browser.screenshot',
      'config.get',
      'config.save',
      'provider.probe',
      'provider.probeFetch',
      'imageGeneration.setDefault',
      'template.list',
      'template.delete',
      'mcp.status',
      'scene.list',
      'scene.create',
      'prompt.search',
      'prompt.read',
      'prompt.save',
      'prompt.archive',
      'prompt.publish',
      'prompt.preview',
      'prompt.snapshot',
    ]) {
      _remoteRpc.register(name, handlers[name]!);
    }
    _remoteRpc.register(
      'core.ping',
      (_) => {
        'ok': true,
        'service': kCoreService,
        'profile': RuntimePaths.current.profile.name,
        'dataRoot': 'mobile/${Zone.current[HeadlessCore._mobileDevice]}',
        'protocolVersion': kCoreProtocolVersion,
        'sessionListEvents': true,
      },
    );
    _remoteRpc.register('group.workspaceDirectories', (params) async {
      final groupId = _requireString(params, 'groupId');
      try {
        await groups.requireGroup(groupId);
      } on GroupException catch (e) {
        throw _groupError(e);
      }
      _checkMobileWorkspacePath(params['path']);
      return _handleWorkspaceListDirs(params);
    });
    for (final name in const [
      'session.create',
      'session.setWorkspace',
      'group.create',
      'group.setWorkspace',
      'workspace.listDirs',
    ]) {
      _remoteRpc.register(name, (params) {
        _checkMobileWorkspacePath(
          params[name == 'workspace.listDirs' ? 'path' : 'workspace'],
        );
        return handlers[name]!(params);
      });
    }
    for (final name in const [
      'profile.save',
      'template.save',
      'template.patch',
      'template.derive',
    ]) {
      _remoteRpc.register(name, (params) async {
        final fields = name == 'template.patch' || name == 'template.derive'
            ? params['changes']
            : params;
        final avatar = fields is Map ? fields['avatarPath'] : null;
        if (avatar case final String path when path.trim().isNotEmpty) {
          await _checkMobileAttachment(_requireAvatarPath(path.trim()));
        }
        return handlers[name]!(params);
      });
    }
    _remoteRpc.register('attachment.upload', (params) async {
      final device = Zone.current[HeadlessCore._mobileDevice] as String;
      final uploaded = await _handleAttachmentUpload(params);
      _mobileUploads.removeWhere((_, v) => v.until.isBefore(DateTime.now()));
      final path = p.normalize(p.absolute(uploaded['path'] as String));
      _mobileUploads[path] = (
        device: device,
        until: DateTime.now().add(const Duration(hours: 1)),
      );
      return {...uploaded, 'path': path};
    });
    _remoteRpc.register('agent.send', (params) async {
      for (final path in _optionalStringList(params, 'attachments')) {
        await _checkMobileAttachment(path);
      }
      return _handleAgentSend(params);
    });
    _remoteRpc.register('attachment.read', (params) async {
      if (params['path'] case final String path) {
        await _checkMobileAttachment(path);
      }
      return _handleAttachmentRead(params);
    });
  }

  void _checkMobileWorkspacePath(Object? value) {
    if (value == null || value == kWorkspaceDrivesRoot) return;
    final path = value is String ? stripWorkspaceInput(value) : null;
    if (path == null ||
        (Platform.isWindows &&
            path.isNotEmpty &&
            !RegExp(r'^[A-Za-z]:[\\/]').hasMatch(path))) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '请选择电脑上的本地目录',
      );
    }
  }

  Future<void> _checkMobileAttachment(String path) async {
    const denied = JsonRpcException(
      JsonRpcErrorCode.invalidParams,
      '附件不属于可访问的聊天记录',
    );
    final file = File(path);
    if (!p.isWithin(p.absolute(attachmentsDir), p.absolute(path)) ||
        !await file.exists() ||
        !p.isWithin(
          await Directory(attachmentsDir).resolveSymbolicLinks(),
          await file.resolveSymbolicLinks(),
        ) ||
        await file.length() > kMaxImageBytes) {
      throw denied;
    }
    final upload = _mobileUploads[p.normalize(p.absolute(path))];
    if (upload != null &&
        upload.device == Zone.current[HeadlessCore._mobileDevice] &&
        upload.until.isAfter(DateTime.now())) {
      return;
    }
    final current = _readLatestConfig();
    if (current.profile?.avatarPath == path ||
        current.agentTypes.values.any((t) => t.avatarPath == path)) {
      return;
    }
    final db = await DatabaseService.database;
    final rows = await db.query(
      'messages',
      columns: ['attachments'],
      where: 'instr(attachments, ?) > 0',
      whereArgs: [jsonEncode(path)],
    );
    for (final row in rows) {
      final attachments = jsonDecode(row['attachments'] as String);
      if (attachments is List &&
          attachments.any(
            (v) => v == path || (v is Map && v['path'] == path),
          )) {
        return;
      }
    }
    throw denied;
  }
}
