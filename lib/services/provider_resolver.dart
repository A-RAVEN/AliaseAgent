import '../models/app_config.dart';
import '../models/provider_config.dart';

/// Built-in template target. It is never inserted in the configured provider table.
const localCodexTarget = '@local/codex';
const localCodexRuntime = ProviderConfig(apiKey: '', baseUrl: '', kind: kProviderKindCodex);

class ProviderResolver {
  final Map<String, ProviderConfig> _providers;

  ProviderResolver(AppConfig config) : _providers = Map.unmodifiable(config.providers);

  ProviderConfig? resolve(String name) => _providers[name] ?? (name == localCodexTarget ? localCodexRuntime : null);
}
