enum ToolCallStatus { executing, done, error }

class ResultItem {
  final String? title;
  final String? url;
  final String? content;

  const ResultItem({this.title, this.url, this.content});

  Map<String, dynamic> toJson() => {
        'title': title,
        'url': url,
        'content': content,
      };

  factory ResultItem.fromJson(Map<String, dynamic> json) {
    return ResultItem(
      title: json['title'] as String?,
      url: json['url'] as String?,
      content: json['content'] as String?,
    );
  }
}

class ResultSection {
  final String label;
  final String? error;
  final List<ResultItem> items;

  const ResultSection({
    required this.label,
    this.error,
    this.items = const [],
  });

  Map<String, dynamic> toJson() => {
        'label': label,
        'error': error,
        'items': items.map((i) => i.toJson()).toList(),
      };

  factory ResultSection.fromJson(Map<String, dynamic> json) {
    return ResultSection(
      label: (json['label'] as String?) ?? '',
      error: json['error'] as String?,
      items: (json['items'] as List<dynamic>?)
              ?.map((e) => ResultItem.fromJson(e as Map<String, dynamic>))
              .toList() ??
          [],
    );
  }
}

/// 一处实际被替换的片段：行号从 1 数起，oldText/newText 是磁盘上真实进出的文本。
class EditHunk {
  final int startLine;
  final String oldText;
  final String newText;

  const EditHunk({
    required this.startLine,
    required this.oldText,
    required this.newText,
  });

  Map<String, dynamic> toJson() => {
        'start_line': startLine,
        'old_text': oldText,
        'new_text': newText,
      };

  factory EditHunk.fromJson(Map<String, dynamic> json) {
    return EditHunk(
      startLine: (json['start_line'] as num?)?.toInt() ?? 0,
      oldText: (json['old_text'] as String?) ?? '',
      newText: (json['new_text'] as String?) ?? '',
    );
  }
}

class ToolCallActivity {
  final String id;
  final String toolName;
  final Map<String, dynamic> input;

  /// `false` = 这条活动**没有**收到过开始参数（结束通知先到 / 旧记录缺字段）：
  /// 界面必须显示「参数信息不可用」，不能把它当成"确认无参数"。
  ///
  /// 真正的无参调用是 `input == {}` 且 `inputAvailable == true`（change
  /// `improve-chat-tool-experience` 任务 1.2 / design D2）。
  final bool inputAvailable;

  final ToolCallStatus status;
  final bool cancelled;
  final String? result;
  final String? resultPreview;
  final List<ResultSection>? resultSections;

  /// edit_file 实际改动的每一处（行号 + 磁盘上真实进出的文本）；非 edit_file 为 null。
  final List<EditHunk>? hunks;

  /// sidecar 因体积过大省略了 hunks 时带的原因（如 "too large"），否则为 null。
  final String? hunksOmitted;

  /// 这次工具调用带回来的图片路径（`read_image` 才有），否则为 null。
  ///
  /// **只存路径**：库里不存字节、不存宽高/媒体类型/字节数（用户要求"历史先只存
  /// 路径"，见 `Message.attachments`）。卡片要显示的那些数字从 `result` 里的文字
  /// 信封解析，解析不到再读一次文件头 —— 存一份元数据只会在源文件被换掉之后撒谎。
  final String? imagePath;

  /// 一次性子运行的诊断元数据（`spawn_subagent` 才有），**不含任何密钥**。
  ///
  /// 父模型可见的 `tool_result.content` 只有子的最终结论；这几项只写进父工具调用的
  /// 活动与 `toolCallsJson`，供诊断和验收读取。
  final String? childSessionId;
  final String? childAgentType;
  final String? childModel;
  final Map<String, dynamic>? childMetering;

  const ToolCallActivity({
    required this.id,
    required this.toolName,
    required this.input,
    this.inputAvailable = true,
    this.status = ToolCallStatus.executing,
    this.cancelled = false,
    this.result,
    this.resultPreview,
    this.resultSections,
    this.hunks,
    this.hunksOmitted,
    this.imagePath,
    this.childSessionId,
    this.childAgentType,
    this.childModel,
    this.childMetering,
  });

  ToolCallActivity copyWith({
    String? id,
    String? toolName,
    Map<String, dynamic>? input,
    bool? inputAvailable,
    ToolCallStatus? status,
    bool? cancelled,
    String? result,
    String? resultPreview,
    List<ResultSection>? resultSections,
    List<EditHunk>? hunks,
    String? hunksOmitted,
    String? imagePath,
    String? childSessionId,
    String? childAgentType,
    String? childModel,
    Map<String, dynamic>? childMetering,
  }) {
    return ToolCallActivity(
      id: id ?? this.id,
      toolName: toolName ?? this.toolName,
      input: input ?? this.input,
      inputAvailable: inputAvailable ?? this.inputAvailable,
      status: status ?? this.status,
      cancelled: cancelled ?? this.cancelled,
      result: result ?? this.result,
      resultPreview: resultPreview ?? this.resultPreview,
      resultSections: resultSections ?? this.resultSections,
      hunks: hunks ?? this.hunks,
      hunksOmitted: hunksOmitted ?? this.hunksOmitted,
      imagePath: imagePath ?? this.imagePath,
      childSessionId: childSessionId ?? this.childSessionId,
      childAgentType: childAgentType ?? this.childAgentType,
      childModel: childModel ?? this.childModel,
      childMetering: childMetering ?? this.childMetering,
    );
  }

  /// 把 `image` 这个字段写成 `{"path": "…"}` —— **只有一个键**。
  ///
  /// 这个形状与请求拼装里 `_toolImagePath` 读的完全一致；多一个键就是违背
  /// "历史只存路径"。
  Map<String, dynamic>? get imageJson =>
      imagePath == null ? null : {'path': imagePath};

  Map<String, dynamic> toJson() => {
        'id': id,
        'toolName': toolName,
        'input': input,
        // 只有"参数未知"才写这个键；真无参/有参的历史形状保持不变。
        if (!inputAvailable) 'inputAvailable': false,
        'status': status.name,
        if (cancelled) 'cancelled': true,
        'result': result,
        'resultPreview': resultPreview,
        if (resultSections != null)
          'resultSections': resultSections!.map((s) => s.toJson()).toList(),
        if (hunks != null && hunks!.isNotEmpty)
          'hunks': hunks!.map((h) => h.toJson()).toList(),
        if (hunksOmitted != null) 'hunksOmitted': hunksOmitted,
        if (imagePath != null) 'image': imageJson,
        if (childSessionId != null) 'child_session_id': childSessionId,
        if (childAgentType != null) 'child_agent_type': childAgentType,
        if (childModel != null) 'child_model': childModel,
        if (childMetering != null) 'child_metering': childMetering,
      };

  factory ToolCallActivity.fromJson(Map<String, dynamic> json) {
    final rawInput = json['input'];
    final input = rawInput is Map
        ? Map<String, dynamic>.from(rawInput)
        : <String, dynamic>{};
    return ToolCallActivity(
      id: json['id'] as String? ?? '',
      toolName: (json['toolName'] ?? json['name']) as String? ?? 'unknown',
      input: input,
      // 显式标记优先；没有标记时，只有 JSON 里真的带了 input 才认为参数已知。
      // 旧记录连 input 键都没有 ⇒ 参数信息不可用（不是"无输入"）。
      inputAvailable: json['inputAvailable'] is bool
          ? json['inputAvailable'] as bool
          : rawInput is Map,
      status: ToolCallStatus.values.byName(
        (json['status'] as String?) ?? 'executing',
      ),
      cancelled: json['cancelled'] == true,
      result: json['result'] as String?,
      resultPreview: json['resultPreview'] as String?,
      resultSections: (json['resultSections'] as List<dynamic>?)
          ?.map((e) => ResultSection.fromJson(e as Map<String, dynamic>))
          .toList(),
      hunks: (json['hunks'] as List<dynamic>?)
          ?.map((e) => EditHunk.fromJson(e as Map<String, dynamic>))
          .toList(),
      hunksOmitted: json['hunksOmitted'] as String?,
      // 只读 `path`：老数据里就算混进了别的键，也不会被带进内存模型。
      imagePath: (json['image'] is Map)
          ? ((json['image'] as Map)['path'] as String?)
          : null,
      childSessionId: json['child_session_id'] as String?,
      childAgentType: json['child_agent_type'] as String?,
      childModel: json['child_model'] as String?,
      childMetering: (json['child_metering'] is Map)
          ? Map<String, dynamic>.from(json['child_metering'] as Map)
          : null,
    );
  }
}