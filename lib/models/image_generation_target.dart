class ImageGenerationTarget {
  final String providerId;
  final String model;
  final String source;
  const ImageGenerationTarget(this.providerId, this.model, this.source);

  static ImageGenerationTarget? parse(Object? raw) {
    if (raw == null) return null;
    if (raw is! Map ||
        raw['provider_id'] is! String ||
        raw['model'] is! String ||
        (raw['source'] != 'catalog' && raw['source'] != 'manual')) {
      throw const FormatException(
        '生图模型需要 provider_id、model 和 catalog/manual 来源',
      );
    }
    final id = (raw['provider_id'] as String).trim();
    final model = (raw['model'] as String).trim();
    if (id.isEmpty || model.isEmpty) {
      throw const FormatException('生图模型与 Provider 不能为空');
    }
    return ImageGenerationTarget(id, model, raw['source'] as String);
  }

  Map<String, dynamic> toJson() => {
    'provider_id': providerId,
    'model': model,
    'source': source,
  };
}
