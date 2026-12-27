## ADDED Requirements

### Requirement: StrictMode-safe worker bootstrap and explicit worker disposal in ReferenceHtmlPreview
`ReferenceHtmlPreview` SHALL NOT rely on a `{ once: true }` message listener in its sandboxed worker bootstrap iframe. Instead, the bootstrap iframe SHALL replace and terminate any previously spawned Web Worker and revoke its Blob URL upon re-initialization or explicit `{ dispose: true }` teardown from `useEffect` cleanup so React `<StrictMode>` double-mounts and prop changes neither drop preview renders nor leak Web Workers.

#### Scenario: ReferenceHtmlPreview renders cleanly after StrictMode double-effect and disposes worker on unmount
- **WHEN** `ReferenceHtmlPreview` mounts under React `<StrictMode>` (invoking effect setup, cleanup, and re-setup) or updates `html`
- **THEN** the second initialization message spawns a fresh sandboxed worker after terminating the previous one and revoking its Blob URL, and unmounting disposes the active worker cleanly.
