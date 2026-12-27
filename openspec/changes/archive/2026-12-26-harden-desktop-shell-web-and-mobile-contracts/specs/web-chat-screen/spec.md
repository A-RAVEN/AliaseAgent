## ADDED Requirements

### Requirement: Keystroke-isolated memoized timeline rendering, virtualization, and bounded client state
`ChatMarkdown` SHALL memoize its rendered output and `remarkPlugins` reference across unrelated parent updates. `GroupView` SHALL isolate composer draft text subscriptions from the message timeline so typing in the composer does not re-render rendered timeline rows, and SHALL virtualize long group timelines while preserving `data-timeline-key` scroll anchor restoration. `App.tsx` SHALL retry transient desktop `initialize()` failures, guard `loadProfile` and `loadGroupOptions` with request generation counters, and cap `attachmentDataUrls` via bounded LRU eviction. `SendTracker` SHALL prune excess old terminal send records from memory and `localStorage` without evicting active sends. `usePrivateHistory` SHALL NOT cancel an active older-page pagination request when an unrelated `revision` update arrives.

#### Scenario: Typing in group composer does not re-render rendered message timeline
- **WHEN** a user types characters into the `GroupView` composer draft input
- **THEN** the composer updates immediately while memoized timeline rows and `ChatMarkdown` instances do not re-render on each keystroke.

#### Scenario: Unrelated group revision does not abort in-flight private history pagination
- **WHEN** a user triggers `more()` to load older private history pages and an unrelated new group message updates `revision` before the page response returns
- **THEN** the in-flight older-page request completes and appends its older rows, and the tail refresh runs afterward instead of cancelling pagination.

#### Scenario: Terminal sends and attachment data URL caches remain bounded
- **WHEN** more than the retention cap of terminal sends complete or more than the cache cap of attachment data URLs are loaded
- **THEN** `SendTracker` prunes the oldest terminal records (keeping all in-flight sends intact) and `App.tsx` evicts the oldest `attachmentDataUrls` entries so re-visiting evicted attachments reloads cleanly.
