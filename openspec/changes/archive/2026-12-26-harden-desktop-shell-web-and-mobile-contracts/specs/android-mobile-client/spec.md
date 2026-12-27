## ADDED Requirements

### Requirement: Audio/video file picker support and WebView crash/recreation safety
Android `ImageSelection` and `MainActivity` SHALL accept WebView file chooser requests for supported audio and video uploads (`video/mp4`, `.mp4`, `.wav`, `.flac`, `.mp3`, `audio/*`, `video/*`) in addition to `image/*`, while continuing to reject `*/*`, empty type lists, and non-media types or `content://` results whose MIME type does not match the requested media category. `MainActivity.onRenderProcessGone` SHALL destroy and clear `previousPage` if the backgrounded page's renderer terminates, and `MainActivity` SHALL reset `imageRequestActive` whenever no active `imageResult` callback exists so Activity recreation or cancellation cannot permanently block file selection.

#### Scenario: Audio and video chooser requests are accepted while arbitrary file types remain blocked
- **WHEN** WebView triggers `onShowFileChooser` with `acceptTypes = ["video/mp4", ".mp4", ".wav", ".flac", ".mp3"]`
- **THEN** `ImageSelection` accepts the request as a media picker and validates returned `content://` URIs against supported audio/video MIME types
- **AND** requests with `["*/*"]` or `["image/*", "text/plain"]` remain rejected.

#### Scenario: Crashed previousPage renderer is cleaned up cleanly
- **WHEN** `onRenderProcessGone` fires for `previousPage` while switching computers
- **THEN** `MainActivity` destroys and clears `previousPage` without leaving a dead WebView reference or crashing on subsequent restore.
