/// Display order within one user turn. Protocol item IDs identify updates;
/// adjacent pieces of the same text item may be separated by tool activity.
class DisplayTurn {
  DisplayTurn(this.turnId);

  final String turnId;
  final _parts = <Map<String, dynamic>>[];
  final _textOrders = <String, List<int>>{};
  final _tools = <String, int>{};
  final _thinking = <String, int>{};

  int get length => _parts.length;
  List<Map<String, dynamic>> partsSince(int order) => _parts.sublist(order);
  List<Map<String, dynamic>> partsForText(String itemId) => [
    for (final i in _textOrders[itemId] ?? const <int>[]) _parts[i],
  ];

  Map<String, dynamic> _add(String kind, Map<String, dynamic> fields) {
    final order = length;
    final part = {
      'turnId': turnId,
      'id': '$kind:$order',
      'order': order,
      'kind': kind,
      ...fields,
    };
    _parts.add(part);
    return part;
  }

  Map<String, dynamic> _setText(int order, String text) =>
      _parts[order] = {..._parts[order], 'text': text};

  Map<String, dynamic> standaloneText(String text) => _add('text', {'text': text});

  Map<String, dynamic> appendText(String itemId, String delta) {
    final orders = _textOrders.putIfAbsent(itemId, () => []);
    if (orders.isNotEmpty && orders.last == length - 1) {
      final last = orders.last;
      return _setText(last, (_parts[last]['text'] as String) + delta);
    }
    orders.add(length);
    return _add('text', {'text': delta});
  }

  Map<String, dynamic> completeText(String itemId, String text) {
    final orders = _textOrders[itemId];
    if (orders == null) return appendText(itemId, text);
    final received = orders.map((i) => _parts[i]['text'] as String).join();
    if (received == text) return _parts[orders.last];
    if (text.startsWith(received)) {
      return appendText(itemId, text.substring(received.length));
    }
    // A provider can correct its deltas on completion. Preserve the earlier
    // boundaries, assigning any remaining characters to the final segment.
    var offset = 0;
    for (final i in orders) {
      final size = (_parts[i]['text'] as String).length;
      var end = i == orders.last
          ? text.length
          : (offset + size).clamp(offset, text.length);
      if (end > offset &&
          end < text.length &&
          text.codeUnitAt(end - 1) & 0xfc00 == 0xd800 &&
          text.codeUnitAt(end) & 0xfc00 == 0xdc00) {
        end++;
      }
      _setText(i, text.substring(offset, end));
      offset = end;
    }
    return _parts[orders.last];
  }

  Map<String, dynamic> tool(String activityId) {
    final order = _tools[activityId];
    if (order != null) return _parts[order];
    _tools[activityId] = length;
    return _add('tool', {'toolId': activityId});
  }

  Map<String, dynamic> thinking(
    String itemId,
    int index,
    String text, {
    bool append = false,
  }) {
    final order = _thinking[itemId];
    if (order == null) {
      _thinking[itemId] = length;
      return _add('thinking', {'index': index, 'text': text});
    }
    return _setText(
      order,
      append ? (_parts[order]['text'] as String) + text : text,
    );
  }
}
