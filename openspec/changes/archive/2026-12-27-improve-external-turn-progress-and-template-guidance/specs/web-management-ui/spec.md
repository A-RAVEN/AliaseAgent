## ADDED Requirements

### Requirement: Template editor guides users to Providers when runtime providers are absent
The templates management view SHALL display a concise inline hint directing users to Provider settings when loading has succeeded without error (`list.current`) and no providers are configured (`providers.length === 0`), and SHALL NOT flash that hint while loading or after a load error. The template editor form SHALL display a concise inline hint inside the execution target grid cell when no external runtime provider (`codex` or `antigravity`, including locally detected runtimes) is present in the available providers list, hiding that hint once any configured or locally detected external runtime provider is available.

#### Scenario: No providers configured shows inline guidance only after clean load
- **WHEN** the templates management view finishes loading cleanly with an empty providers list
- **THEN** the add-template button remains disabled and a concise inline hint directs the user to configure a provider in Provider settings; the hint is not shown while loading or when loading fails

#### Scenario: Template editor without external providers shows concise external runtime guidance
- **WHEN** the user opens the template editor and only gateway providers are available (neither configured nor locally detected Codex or Antigravity)
- **THEN** a concise inline hint inside the execution target grid cell directs the user to Provider settings for external runtimes, and the hint is hidden when a configured or locally detected Codex or Antigravity provider is present
