/// Offline help for the authoring and collaboration workflow.
/// Live catalog values (providers, models, tools) come from template.list.
const managementMethodHelp = <String, Map<String, Object>>{
  'imageGeneration.setDefault': {
    'required': ['target'],
    'paramsExample': {'target': {'provider_id':'P','model':'qwen-token-plan/example','source':'catalog'}},
    'resultExample': {'target': {'provider_id':'P','model':'qwen-token-plan/example','source':'catalog'}},
    'notes': 'target 可为 null 以清除默认目标。Provider 稳定 ID 见 config.get。模板级覆盖使用 template.patch 的 imageGenerationModel。',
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
    'notes': 'changes 使用 template.list 的 fields 中的键。tools 替换整表，[] 清空。省略的字段保留。changes.imageGenerationModel 可固定 {provider_id,model,source} 或传 null 跟随全局。',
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
    'notes': 'name 必须是新名称。使用 changes: {} 可复制原模板及生图覆盖，changes.imageGenerationModel 可替换或清除覆盖。',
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
    'notes': '等待单聊执行结果。检查 status 和 error。',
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
        '至少提供一个要改的字段。ownerMemberId 使用 group.member.add 返回的 member.id。显式 null 取消群主。',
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
