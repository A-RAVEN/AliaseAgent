/// Offline help for the authoring and collaboration workflow.
/// Live catalog values (providers, models, tools) come from template.list.
const _examples = <String, Map<String, Object>>{
  'core.shutdown': {
    'required': [],
    'paramsExample': {},
    'resultExample': {'ok': true},
    'notes': '先返回，再关闭所连接的核心。',
  },
  'debug.stall': {
    'required': ['seconds'],
    'paramsExample': {'seconds': 1},
    'resultExample': {'ok': true, 'stalledSeconds': 1},
    'notes': '仅 core.debug_hooks=true 可用，秒数必须为正整数。',
  },
  'session.list': {
    'required': [],
    'paramsExample': {},
    'resultExample': {'sessions': []},
    'notes': '按更新时间列出顶层会话。',
  },
  'workspace.show': {
    'required': ['target'],
    'paramsExample': {'target': 'mobileAccess'},
    'resultExample': {'requested': true},
    'notes': '向同一核心的本机工作区发送导航请求。session 和 group 须传已有的 id。'
        '返回值只确认请求已发出，不确认存在窗口或已显示。',
  },
  'session.delete': {
    'required': ['sessionId'],
    'paramsExample': {'sessionId': 'S'},
    'resultExample': {'sessionId': 'S', 'deleted': true},
    'notes': '使用 session.list 取得单聊标识。',
  },
  'session.rename': {
    'required': ['sessionId', 'title'],
    'paramsExample': {'sessionId': 'S', 'title': '工作记录'},
    'resultExample': {
      'session': {'id': 'S', 'title': '工作记录'},
    },
    'notes': '返回更新后的会话。',
  },
  'session.switchTemplate': {
    'required': ['sessionId', 'templateName'],
    'paramsExample': {'sessionId': 'S', 'templateName': 'general'},
    'resultExample': {
      'sessionId': 'S',
      'agentType': 'general',
      'templateName': 'general',
    },
    'notes': '使用已有模板，目标为单聊。',
  },
  'session.setWorkspace': {
    'required': ['sessionId', 'workspace'],
    'paramsExample': {'sessionId': 'S', 'workspace': 'C:/稿件'},
    'resultExample': {
      'session': {'id': 'S', 'workspace': 'C:/稿件'},
    },
    'notes': '使用 PC 上存在的绝对目录，运行中可能被拒绝。',
  },
  'workspace.listDirs': {
    'required': [],
    'paramsExample': {},
    'resultExample': {
      'path': 'C:/',
      'parent': null,
      'directories': [],
      'exists': true,
      'isDirectory': true,
    },
    'notes': '省略路径使用应用目录，@drives 列出 Windows 盘符。',
  },
  'tool.detail': {
    'required': ['sessionId', 'toolCallId', 'detailRef'],
    'paramsExample': {'sessionId': 'S', 'toolCallId': 'T', 'detailRef': 'R'},
    'resultExample': {'id': 'T', 'name': 'read_file'},
    'notes': '从原消息的紧凑工具记录取 detailRef，详情版本或归属不符会拒绝。',
  },
  'context.detail': {
    'required': ['sessionId', 'capturedAt'],
    'paramsExample': {
      'sessionId': 'S',
      'capturedAt': '2026-12-11T00:00:00.000Z',
    },
    'resultExample': {'messages': [], 'tools': []},
    'notes': '时间取自最近一次快照，版本已变化需重新查询。',
  },
  'agent.cancel': {
    'required': ['sessionId'],
    'paramsExample': {'sessionId': 'S'},
    'resultExample': {'sessionId': 'S', 'cancelled': false},
    'notes': '群中可指定 memberId；检查 cancelled、reason 和 reactionChainStopped。',
  },
  'config.get': {
    'required': [],
    'paramsExample': {},
    'resultExample': {'missing': false, 'providers': {}, 'agentTypes': {}},
    'notes': '返回经过脱敏的生效配置。',
  },
  'config.save': {
    'required': ['providers'],
    'paramsExample': {
      'providers': {
        'gateway': {'base_url': 'https://example.org'},
      },
    },
    'resultExample': {
      'config': {'providers': {}},
    },
    'notes': '提交完整供应商表；遗漏已有项会删除，省略已有密钥可保留原值。',
  },
  'profile.save': {
    'required': ['avatarPath'],
    'paramsExample': {'avatarPath': ''},
    'resultExample': {
      'profile': {'avatarPath': null},
    },
    'notes': '空串清除头像；非空时使用已上传附件的路径。',
  },
  'provider.probe': {
    'required': ['providerName'],
    'paramsExample': {'providerName': 'gateway'},
    'resultExample': {'ok': true, 'entries': [], 'added': 0},
    'notes': '探测已保存的供应商并更新目录；失败原因见 error。',
  },
  'provider.probeFetch': {
    'required': ['baseUrl', 'apiKey'],
    'paramsExample': {'baseUrl': 'https://example.org', 'apiKey': 'example'},
    'resultExample': {'ok': true, 'entries': []},
    'notes': '仅探测网关目录，返回 ok 和 error。',
  },
  'template.delete': {
    'required': ['templateName'],
    'paramsExample': {'templateName': '审阅员'},
    'resultExample': {'templateName': '审阅员', 'deleted': true},
    'notes': '默认模板和在用模板无法删除。',
  },
  'attachment.upload': {
    'required': ['filename', 'base64'],
    'paramsExample': {'filename': 'sample.png', 'base64': '<base64>'},
    'resultExample': {
      'path': 'C:/附件/sample.png',
      'bytes': 100,
      'mediaType': 'image/png',
    },
    'notes': '传入完整受支持图片的 base64 编码。',
  },
  'attachment.read': {
    'required': [],
    'paramsExample': {'path': 'C:/附件/sample.png'},
    'resultExample': {
      'bytes': 100,
      'mediaType': 'image/png',
      'base64': '<base64>',
    },
    'notes': '按附件路径读取，或按工具所属会话和调用标识读取。',
  },
  'generatedImage.read': {
    'required': ['sessionId', 'attachmentId'],
    'paramsExample': {'sessionId': 'S', 'attachmentId': 'A'},
    'resultExample': {'mediaType': 'image/png', 'base64': '<base64>'},
    'notes': '群内指定 memberId 或 publicSeq，分别读取所属成员或公开消息中的图片。',
  },
  'reference.preview': {
    'required': ['sessionId', 'seq', 'target'],
    'paramsExample': {'sessionId': 'S', 'seq': 1, 'target': 'note.md'},
    'resultExample': {
      'path': 'note.md',
      'kind': 'markdown',
      'content': '稿件',
      'truncated': false,
    },
    'notes': 'target 必须来自该条消息的文件引用。',
  },
  'group.delete': {
    'required': ['groupId'],
    'paramsExample': {'groupId': 'G'},
    'resultExample': {'groupId': 'G', 'deleted': true},
    'notes': '停止反应链并删除该群及关联历史。',
  },
  'group.member.remove': {
    'required': ['groupId', 'memberId'],
    'paramsExample': {'groupId': 'G', 'memberId': 'M'},
    'resultExample': {'groupId': 'G', 'memberId': 'M', 'removed': true},
    'notes': '移除成员，已有群消息保留。',
  },
  'group.member.update': {
    'required': ['groupId', 'memberId'],
    'paramsExample': {'groupId': 'G', 'memberId': 'M', 'name': '审稿员'},
    'resultExample': {
      'groupId': 'G',
      'member': {'id': 'M', 'name': '审稿员'},
    },
    'notes': '省略字段保留；expectedRevision 可检查并发修改。',
  },
  'group.view': {
    'required': ['groupId', 'memberId'],
    'paramsExample': {'groupId': 'G', 'memberId': 'M'},
    'resultExample': {'groupId': 'G', 'memberId': 'M', 'snapshot': null},
    'notes': '返回该成员本次运行最近一次上下文；外部成员返回说明。',
  },
  'group.setWorkspace': {
    'required': ['groupId', 'workspace'],
    'paramsExample': {'groupId': 'G', 'workspace': 'C:/稿件'},
    'resultExample': {
      'group': {'id': 'G', 'workspace': 'C:/稿件'},
    },
    'notes': '设置全组的已有绝对目录，运行中返回 busy。',
  },
  'mcp.status': {
    'required': [],
    'paramsExample': {},
    'resultExample': {'servers': []},
    'notes': '读取已配置 MCP 服务的连接状态。',
  },
  'browser.screenshot': {
    'required': ['sessionId'],
    'paramsExample': {'sessionId': 'S'},
    'resultExample': {'ok': true, 'mime': 'image/jpeg', 'image': '<base64>'},
    'notes': '只读取现有浏览器会话，无存活页面时返回错误。',
  },
  'group.task.get': {
    'required': ['groupId', 'clientSendId'],
    'paramsExample': {'groupId': 'G', 'clientSendId': 'send-1'},
    'resultExample': {
      'groupId': 'G',
      'clientSendId': 'send-1',
      'status': 'unknown',
      'userSeq': null,
      'stopReason': null,
      'evidenceCompleteness': 'unknown',
      'routingDecisions': [],
      'steps': [],
      'publicMessages': [],
      'toolSummaries': [],
      'nextCursor': null,
    },
    'notes': '按 nextCursor 续查各页。accepted、running 和 unknown 可等待；completed 表示执行结束，查看 publicMessages 核对交付。失败、取消、中断、触发被取代和旧证据不足分别返回 failed、cancelled、interrupted、superseded、indeterminate。',
  },
  'imageGeneration.setDefault': {
    'required': ['target'],
    'paramsExample': {
      'target': {
        'provider_id': 'P',
        'model': 'qwen-token-plan/example',
        'source': 'catalog',
      },
    },
    'resultExample': {
      'target': {
        'provider_id': 'P',
        'model': 'qwen-token-plan/example',
        'source': 'catalog',
      },
    },
    'notes':
        'target 可为 null 以清除默认目标。Provider 稳定 ID 见 config.get。模板级覆盖使用 template.patch 的 imageGenerationModel。',
  },
  'scene.list': {
    'required': [],
    'paramsExample': {},
    'resultExample': {
      'scenes': [
        {'id': 'S', 'name': '开发协作'},
      ],
    },
    'notes': '列出当前环境的场景。共享素材目录使用保留 ID shared。',
  },
  'scene.create': {
    'required': ['name'],
    'paramsExample': {'name': '开发协作'},
    'resultExample': {
      'scene': {'id': 'S', 'name': '开发协作'},
    },
    'notes': '创建场景，后续使用返回的 ID。',
  },
  'prompt.search': {
    'required': ['sceneId'],
    'paramsExample': {'sceneId': 'S', 'query': '验收'},
    'resultExample': {
      'items': [
        {'id': 'R', 'kind': 'role', 'name': '验收员', 'revision': 1},
      ],
    },
    'notes': '按场景检索摘要。要查看共享库，请明确传入 shared。',
  },
  'prompt.read': {
    'required': ['sceneId', 'id', 'revision'],
    'paramsExample': {'sceneId': 'S', 'id': 'R', 'revision': 1},
    'resultExample': {
      'item': {'id': 'R', 'revision': 1, 'body': '复核交付记录。'},
    },
    'notes': '读取指定修订的正文。',
  },
  'prompt.save': {
    'required': ['sceneId', 'name', 'kind', 'summary', 'body'],
    'paramsExample': {
      'sceneId': 'S',
      'kind': 'role',
      'name': '验收员',
      'summary': '复核交付',
      'body': '核对证据后给出结论。',
      'capabilities': ['read_file'],
    },
    'resultExample': {
      'item': {'id': 'R', 'revision': 1},
    },
    'notes':
        '新建时省略 id，修订时同时传 id 与 baseRevision。角色支持 duties、deliverables、capabilities 字符串数组。',
  },
  'prompt.archive': {
    'required': ['sceneId', 'id', 'revision'],
    'paramsExample': {'sceneId': 'S', 'id': 'R', 'revision': 1},
    'resultExample': {'ok': true},
    'notes': '归档后默认搜索不再列出，原修订保留。',
  },
  'prompt.publish': {
    'required': ['sceneId', 'id', 'revision'],
    'paramsExample': {'sceneId': 'S', 'id': 'R', 'revision': 1},
    'resultExample': {
      'item': {'id': 'SH', 'sceneId': 'shared', 'revision': 1},
    },
    'notes': '把指定修订作为独立的可复用素材发布到共享库。',
  },
  'prompt.preview': {
    'required': [],
    'paramsExample': {
      'promptComposition': {
        'sceneId': 'S',
        'role': {'id': 'R', 'revision': 1},
        'fragments': [],
      },
      'systemPrompt': '阅读工件。',
      'tools': ['read_file'],
    },
    'resultExample': {
      'rendered': '阅读工件。\n\n核对证据后给出结论。',
      'segments': [
        {'source': 'system_prompt', 'text': '阅读工件。'},
        {
          'source': 'role',
          'id': 'R',
          'revision': 1,
          'sceneId': 'S',
          'name': '验收员',
          'text': '核对证据后给出结论。',
        },
      ],
      'missingCapabilities': [],
    },
    'notes':
        '预览草稿不落盘。可传 promptComposition、systemPrompt、tools、commonNotes、privateNotes 和 systemPromptAppend。已建群用 groupId 读取群共用说明。',
  },
  'prompt.snapshot': {
    'required': ['sessionId'],
    'paramsExample': {'sessionId': 'G', 'memberId': 'M'},
    'resultExample': {
      'snapshot': {'rendered': '该成员定稿的实际文本', 'segments': []},
    },
    'notes': '读取已保存的实例快照。单聊省略 memberId，无快照时返回 null。',
  },
  'core.ping': {
    'required': [],
    'paramsExample': {},
    'resultExample': {'ok': true, 'profile': 'dev', 'protocolVersion': 1},
  },
  'template.list': {
    'required': [],
    'paramsExample': {'includeLocalCodex': true},
    'resultExample': {
      'templates': [
        {'name': '审稿员', 'system_prompt': '阅读稿件'},
      ],
      'executionTargets': [
        {
          'provider': '网关',
          'kind': 'gateway',
          'models': [
            {'id': 'example-model'},
          ],
          'modelRequired': true,
          'recommendedTools': ['read_file'],
        },
      ],
      'tools': ['read_file'],
      'defaultTools': ['read_file'],
      'toolGroups': [
        {
          'id': 'file-read',
          'label': '查找与读取文件',
          'tools': [
            {'name': 'read_file', 'summary': '读取文本文件'},
          ],
        },
      ],
    },
    'notes':
        '按 toolGroups[].id 找到组，再取组内 tools[].name。新模板的建议取所选 executionTargets[].recommendedTools。提交 tools 时使用具体工具名。仍可通过 tools、defaultTools、fields、thinkingEfforts 和 allowedModalities 取得原有选择。includeLocalCodex 探测本机可执行文件。',
  },
  'template.save': {
    'required': ['name', 'provider'],
    'paramsExample': {
      'name': '审稿员',
      'provider': '网关',
      'model': 'example-model',
      'systemPrompt': '阅读稿件。\n引用原文中的"关键句"。',
      'tools': ['read_file'],
    },
    'resultExample': {
      'template': {'name': '审稿员', 'system_prompt': '阅读稿件。\n引用原文中的"关键句"。'},
      'created': true,
    },
    'notes':
        '从 template.list 选执行目标、模型和工具。执行目标要求模型时，model 必填。本机 Codex 可留空模型。新增时省略 originalName。可选 imageGenerationModel 使用 {provider_id,model,source}，null 跟随全局。',
  },
  'template.patch': {
    'required': ['name', 'changes'],
    'paramsExample': {
      'name': '审稿员',
      'changes': {'systemPrompt': '先核对引文，再总结。'},
    },
    'resultExample': {
      'template': {'name': '审稿员', 'system_prompt': '先核对引文，再总结。'},
      'created': false,
    },
    'notes':
        'changes 使用 template.list 的 fields 中的键。tools 替换整表，[] 清空。省略的字段保留。changes.imageGenerationModel 可固定 {provider_id,model,source} 或传 null 跟随全局。',
  },
  'template.derive': {
    'required': ['source', 'name', 'changes'],
    'paramsExample': {
      'source': '审稿员',
      'name': '事实核查员',
      'changes': {'systemPrompt': '核对事实与引文。'},
    },
    'resultExample': {
      'template': {'name': '事实核查员', 'system_prompt': '核对事实与引文。'},
      'created': true,
    },
    'notes':
        'name 必须是新名称。使用 changes: {} 可复制原模板及生图覆盖，changes.imageGenerationModel 可替换或清除覆盖。',
  },
  'session.create': {
    'required': [],
    'paramsExample': {
      'title': '审阅样稿',
      'agentType': '审稿员',
      'workspace': 'C:\\稿件',
    },
    'resultExample': {
      'session': {'id': 'S1', 'title': '审阅样稿'},
    },
    'notes': 'agentType 引用已保存的模板。workspace 可省略，指定时使用已存在的绝对目录。',
  },
  'agent.send': {
    'required': ['sessionId', 'text'],
    'paramsExample': {'sessionId': 'S1', 'text': '请读取 sample.md 并总结。'},
    'resultExample': {
      'sessionId': 'S1',
      'status': 'completed',
      'finalText': '已读完。',
      'error': null,
    },
    'notes':
        '等待单聊执行结果。可带 clientSendId，并用 send.status 独立核对。带附件时可用 expectImagesSupported 声明已确认的图片输入能力，实例能力变化会在受理前拒绝。',
  },
  'session.imageCapability': {
    'required': ['sessionId'],
    'paramsExample': {'sessionId': 'S1'},
    'resultExample': {'templateName': 'general', 'imagesSupported': true},
    'notes': '读取活动单聊实例的图片输入能力。未创建实例时按当前模板解析。',
  },
  'send.status': {
    'required': ['sessionId', 'clientSendId'],
    'paramsExample': {'sessionId': 'S1', 'clientSendId': 'submit-1'},
    'resultExample': {
      'sessionId': 'S1',
      'clientSendId': 'submit-1',
      'status': 'accepted',
      'userSeq': 22,
    },
    'notes': '查询已接受、终态或未知状态。群聊的 sessionId 使用 groupId。',
  },
  'message.query': {
    'required': ['sessionId', 'pageSize'],
    'paramsExample': {'sessionId': 'S1', 'pageSize': 100, 'anchor': 'tail'},
    'resultExample': {
      'sessionId': 'S1',
      'pageSize': 100,
      'messages': [],
      'groupActivities': [],
      'nextCursor': null,
      'prevCursor': null,
    },
    'notes':
        '群聊使用 groupId 作为 sessionId。messages 按 seq 对照公开回复，groupActivities 按 triggerSeq 和成员核对操作者可见工具摘要。cursor 前向分页，before 反向分页，两者互斥。',
  },
  'group.create': {
    'required': [],
    'paramsExample': {
      'title': '编辑部',
      'workspace': 'C:\\稿件',
      'reactionsEnabled': true,
    },
    'resultExample': {
      'group': {'id': 'G1', 'title': '编辑部'},
    },
  },
  'group.list': {
    'required': [],
    'paramsExample': {},
    'resultExample': {
      'groups': [
        {'id': 'G1', 'title': '编辑部', 'ownerMemberId': 'M1', 'members': []},
      ],
    },
  },
  'group.member.add': {
    'required': ['groupId', 'name', 'templateName'],
    'paramsExample': {'groupId': 'G1', 'name': '主编', 'templateName': '主编'},
    'resultExample': {
      'groupId': 'G1',
      'member': {'id': 'M1', 'name': '主编', 'template': '主编'},
    },
  },
  'group.update': {
    'required': ['groupId'],
    'paramsExample': {'groupId': 'G1', 'ownerMemberId': 'M1'},
    'resultExample': {
      'group': {'id': 'G1', 'ownerMemberId': 'M1'},
    },
    'notes':
        '至少提供一个要改的字段。ownerMemberId 使用 group.member.add 返回的 member.id。显式 null 取消群主。commonNotes 为群公告，省略时保留原值，空串清空。',
  },
  'group.send': {
    'required': ['groupId'],
    'paramsExample': {'groupId': 'G1', 'text': '请安排审阅 sample.md 并给出结论。'},
    'resultExample': {
      'groupId': 'G1',
      'sessionId': 'G1',
      'status': 'started',
      'triggerSeq': 1,
    },
    'notes': '开启反应链时，省略 speaker 发起不点名任务。用返回的 triggerSeq 匹配 group.chain。',
  },
  'group.step.retry': {
    'required': ['groupId', 'stepId', 'attemptId'],
    'paramsExample': {'groupId': 'G1', 'stepId': 'S1', 'attemptId': 'A1'},
    'resultExample': {'groupId': 'G1', 'status': 'running'},
    'notes': '从 group.chain 的 canRetry 步骤取两个标识。返回最新链快照，旧版本重发不会重复执行。',
  },
  'group.step.end': {
    'required': ['groupId', 'stepId', 'attemptId'],
    'paramsExample': {'groupId': 'G1', 'stepId': 'S1', 'attemptId': 'A1'},
    'resultExample': {'groupId': 'G1', 'status': 'completed'},
    'notes': '结束 canEnd 的暂停步骤，保留已完成工作并返回最新链快照。',
  },
  'group.chain': {
    'required': ['groupId'],
    'paramsExample': {'groupId': 'G1'},
    'resultExample': {
      'groupId': 'G1',
      'sessionId': 'G1',
      'status': 'completed',
      'triggerSeq': 1,
      'rounds': 1,
      'stopReason': 'all_passed',
      'error': null,
      'routingDecisions': [
        {
          'triggerSeq': 1,
          'ownerMemberId': 'M1',
          'selectedMemberIds': ['M2'],
          'fallback': false,
        },
      ],
      'steps': [
        {
          'memberId': 'M2',
          'source': 'reaction',
          'status': 'replied',
          'triggerSeq': 1,
          'publicSeq': 2,
          'finalText': '已读完。',
          'error': null,
        },
      ],
    },
    'notes':
        '仅返回当前或最近一条链。先匹配 triggerSeq，再检查 status 和 steps；group.send 的 started 只表示已接受。',
  },
};

// Parameter types absent from the minimal call example, and nullable fields.
const _parameterTypes = <String, Map<String, String>>{
  'core.ping': {'compactEvents': 'boolean', 'desktopChallenge': 'string'},
  'workspace.listDirs': {'path': 'string'},
  'tool.detail': {'memberId': 'string', 'messageId': 'string'},
  'context.detail': {'memberId': 'string'},
  'agent.cancel': {'memberId': 'string'},
  'provider.probeFetch': {'providerName': 'string'},
  'attachment.read': {
    'path': 'string',
    'sessionId': 'string',
    'toolCallId': 'string',
    'memberId': 'string',
  },
  'generatedImage.read': {'memberId': 'string', 'publicSeq': 'integer'},
  'reference.preview': {'memberId': 'string'},
  'group.member.update': {
    'name': 'string',
    'templateName': 'string',
    'overrides': 'object',
    'clearOverrides': 'boolean',
    'expectedRevision': 'string',
  },
  'group.view': {'compact': 'boolean'},
  'browser.screenshot': {
    'groupId': 'string',
    'memberId': 'string',
    'quality': 'integer',
    'maxWidth': 'integer',
  },
  'group.task.get': {'cursor': 'integer', 'pageSize': 'integer'},
  'imageGeneration.setDefault': {'target': 'object|null'},
  'prompt.search': {'tags': 'string[]', 'kind': 'string', 'query': 'string'},
  'prompt.save': {
    'tags': 'string[]',
    'capabilities': 'string[]',
    'deliverables': 'string[]',
    'duties': 'string[]',
    'baseRevision': 'integer',
    'id': 'string',
  },
  'prompt.archive': {'baseRevision': 'integer'},
  'prompt.preview': {
    'promptComposition': 'object|null',
    'tools': 'string[]',
    'systemPrompt': 'string',
    'commonNotes': 'string',
    'privateNotes': 'string',
    'systemPromptAppend': 'string',
    'groupId': 'string',
    'sessionId': 'string',
    'memberId': 'string',
  },
  'template.save': {
    'model': 'string',
    'thinkingEffort': 'string',
    'inputModalities': 'string[]',
    'maxContextTokens': 'integer|string',
    'compactionThresholdPercent': 'integer',
    'compactionWaitThresholdPercent': 'integer',
    'originalName': 'string',
    'avatarPath': 'string',
    'imageGenerationModel': 'object|null',
    'promptComposition': 'object|null',
    'tools': 'string[]',
  },
  'session.create': {
    'overrides': 'object',
    'promptComposition': 'object|null',
    'commonNotes': 'string',
    'privateNotes': 'string',
  },
  'agent.send': {
    'attachments': 'string[]',
    'clientSendId': 'string',
    'expectImagesSupported': 'boolean',
  },
  'message.query': {
    'cursor': 'integer',
    'before': 'integer',
    'compact': 'boolean',
  },
  'group.create': {
    'commonNotes': 'string',
    'parallelEnabled': 'boolean',
    'maxRounds': 'integer|null',
  },
  'group.member.add': {
    'overrides': 'object',
    'promptComposition': 'object|null',
    'commonNotes': 'string',
    'privateNotes': 'string',
  },
  'group.update': {
    'reactionsEnabled': 'boolean',
    'parallelEnabled': 'boolean',
    'maxRounds': 'integer|null',
    'ownerMemberId': 'string|null',
    'commonNotes': 'string',
  },
  'group.send': {'speaker': 'string', 'clientSendId': 'string'},
};

const _conditions = <String, String>{
  'tool.detail': '群聊必传 memberId；单聊省略 memberId。',
  'context.detail': '群聊必传 memberId；单聊省略 memberId。',
  'attachment.read': '传 path，或者同时传 sessionId 和 toolCallId。群成员工具图片另传 memberId。',
  'generatedImage.read': '群聊必须在 memberId 和 publicSeq 中选择一个。',
  'browser.screenshot': '群成员页面同时传 groupId 和 memberId。',
  'template.save': '网关必须提供 model，本机 Codex 可省略。',
  'agent.send': 'expectImagesSupported 仅在含附件时接受。',
  'group.update': '至少提供一个设置字段。',
  'group.send': '无文本须指定 speaker；关闭反应时须指定 speaker 或正文 @成员。',
  'message.query': 'cursor 和 before 互斥；pageSize 为正整数。',
  'prompt.save':
      '新建需要 kind、name、summary、body；修订需要 id 与 baseRevision，可只提交更改的内容。',
  'prompt.archive': 'revision 或 baseRevision 提供当前修订号。',
  'group.task.get': 'pageSize 范围 1..100；续页传上一页 nextCursor。',
};

String _jsonType(Object? value) => switch (value) {
  String() => 'string',
  int() => 'integer',
  bool() => 'boolean',
  List() => 'array',
  Map() => 'object',
  _ => 'null',
};

final managementMethodHelp = <String, Map<String, Object>>{
  for (final entry in _examples.entries)
    entry.key: {
      ...entry.value,
      'parameters': {
        for (final param in (entry.value['paramsExample'] as Map).entries)
          param.key as String: _jsonType(param.value),
        ...?_parameterTypes[entry.key],
      },
      'conditions': [?_conditions[entry.key]],
      'errors': {
        '-32601': '目标核心未注册此方法，请核对版本。',
        '-32602': '参数或目标状态不符合要求，详见核心返回的 message。',
        '-32603': '核心执行错误，详见 message。',
      },
    },
};
