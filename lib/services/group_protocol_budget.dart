/// Corrections granted to one attempt to complete a structured group step.
class GroupProtocolBudget {
  static const int limit = 4;
  int _used = 0;

  int get used => _used;

  bool tryCorrect() {
    if (_used >= limit) return false;
    _used++;
    return true;
  }
}
