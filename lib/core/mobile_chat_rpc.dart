part of 'headless_core.dart';

/// The public gateway gets its own dispatcher. Register chat methods explicitly.
extension on HeadlessCore {
  void _registerMobileMethods(Map<String, JsonRpcMethod> handlers) {
    for (final name in const [
      'session.list',
      'message.query',
      'agent.cancel',
      'send.status',
      'group.list',
      'group.view',
      'group.chain',
      'group.send',
      'tool.detail',
      'reference.preview',
      'generatedImage.read',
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
    _remoteRpc.register(
      'config.get',
      (_) => {
        'missing': false,
        'profile': _profilePayload(config.profile),
        'agentTypes': {
          for (final e in config.agentTypes.entries)
            e.key: {'input_modalities': e.value.inputModalities},
        },
      },
    );
    _remoteRpc.register('group.workspaceDirectories', (params) async {
      if (params.keys.any((key) => key != 'groupId' && key != 'path')) {
        throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          '群目录选择参数无效',
        );
      }
      final groupId = _requireString(params, 'groupId');
      try {
        await groups.requireGroup(groupId);
      } on GroupException catch (e) {
        throw _groupError(e);
      }
      _checkMobileWorkspacePath(params['path']);
      return _handleWorkspaceListDirs(params);
    });
    _remoteRpc.register(
      'template.list',
      (_) => {
        'templates': [
          for (final e in config.agentTypes.entries)
            {
              'name': e.key,
              'avatar_path': e.value.avatarPath,
              'tools': e.value.tools,
            },
        ],
      },
    );
    for (final name in [
      'session.create',
      'session.switchTemplate',
      'group.create',
      'group.member.add',
      'group.update',
      'group.setWorkspace',
      'group.member.remove',
      'session.rename',
      'session.delete',
      'group.delete',
    ]) {
      final keys = switch (name) {
        'session.create' => {'title', 'agentType'},
        'session.switchTemplate' => {'sessionId', 'templateName'},
        'group.create' => {'title'},
        'group.setWorkspace' => {'groupId', 'workspace'},
        'group.member.add' => {'groupId', 'templateName', 'name'},
        'group.update' => {
          'groupId',
          'ownerMemberId',
          'maxRounds',
          'parallelEnabled',
          'reactionsEnabled',
          'commonNotes',
        },
        'group.member.remove' => {'groupId', 'memberId'},
        'session.rename' => {'sessionId', 'title'},
        'session.delete' => {'sessionId'},
        _ => {'groupId'},
      };
      _remoteRpc.register(name, (params) {
        if (params.keys.any((k) => !keys.contains(k))) {
          throw const JsonRpcException(
            JsonRpcErrorCode.invalidParams,
            '此设置仅可在电脑上修改',
          );
        }
        if (name == 'group.setWorkspace') {
          _checkMobileWorkspacePath(params['workspace']);
        }
        return handlers[name]!(params);
      });
    }
    _remoteRpc.register('attachment.upload', (params) async {
      final device = Zone.current[HeadlessCore._mobileDevice] as String;
      final uploaded = await _handleAttachmentUpload(params);
      _mobileUploads.removeWhere((_, v) => v.until.isBefore(DateTime.now()));
      _mobileUploads[uploaded['path'] as String] = (
        device: device,
        until: DateTime.now().add(const Duration(hours: 1)),
      );
      return uploaded;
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
    if (value is! String ||
        (Platform.isWindows &&
            !RegExp(r'^[A-Za-z]:[\\/]').hasMatch(stripWorkspaceInput(value)))) {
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
    final upload = _mobileUploads[path];
    if (upload != null &&
        upload.device == Zone.current[HeadlessCore._mobileDevice] &&
        upload.until.isAfter(DateTime.now())) {
      return;
    }
    if (config.profile?.avatarPath == path ||
        config.agentTypes.values.any((t) => t.avatarPath == path)) {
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
