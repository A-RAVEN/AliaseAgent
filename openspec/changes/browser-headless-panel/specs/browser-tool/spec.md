## MODIFIED Requirements

### Requirement: Independent agent-driven browser
The system SHALL expose browser tools (`browser_navigate`, `browser_click`, `browser_type`, `browser_snapshot`) that are independent of `web_search`, letting the agent drive a real **headless** browser to navigate, interact, and read pages. They SHALL share one persistent **headless** browser session **per context** — a task's successive steps land in the same session, while two different contexts get separate sessions with their own pages, cookies and storage. A single Python worker process SHALL host one browser process (`chromium.launch()` once, `headless=True`) and give each context its own `BrowserContext`; instantiating a browser per context is forbidden. The browser SHALL have no user-visible OS window by default (headless); optional visibility is provided only by the on-demand in-app screenshot panel, never by a headed OS window. It SHALL support a `stats` command reporting the browser process identifier and live context count. Each context SHALL record the worker generation to which its browser session belongs. Process start, stop, handle replacement and generation advancement SHALL be serialized by one worker-lifecycle lock, with the command lock nested inside it; they SHALL NOT write shared handles outside that lock. Commands for an unknown context SHALL fail visibly and SHALL NOT silently create a fresh session. The tools SHALL be driven programmatically via the sidecar, NOT through a harness MCP (the model endpoint does not support MCP server tools). The tool_use loop depth needed for multi-step was confirmed by the original change's pre-apply verification (task 1.1, 2026-09-06, then located in lib/main.dart); the loop now lives in `lib/services/agent.dart` (`while(true)` loop, tool results fed back as user messages, 50-turn cap `if (turn >= 50)`), so no extra front-end depth work is needed.

#### Scenario: Agent navigates and interacts across steps
- **WHEN** the agent issues successive browser commands (`browser_navigate`, `browser_click`, `browser_type`) in one task
- **THEN** they operate on the same persistent browser session, and the prior step's state carries to the next

#### Scenario: Two contexts do not share a browser session
- **WHEN** context 甲 navigates to page A and context 乙 then navigates to page B
- **THEN** 乙's navigation SHALL NOT move 甲's page; a `browser_snapshot` from 甲 SHALL still read page A

#### Scenario: Two contexts share one browser process
- **WHEN** the worker has contexts for 甲 and 乙 and reports `stats`
- **THEN** the reported browser process identifier SHALL be the same for both, and the context count SHALL be 2; a second `chromium.launch()` for 乙 SHALL make this fail

#### Scenario: A closed window is reported once per context
- **WHEN** the shared browser worker dies while both context 甲 and context 乙 have a session
- **THEN** each of 甲 and 乙 SHALL receive a detectable failure saying its session is gone before **that context** is allowed to continue; one context may report and reopen before the other calls again, but no context may skip its own failure

#### Scenario: Another context restarts the worker first
- **WHEN** the worker has died, context 甲 reports the death and successfully reopens the worker, and only then context 乙 issues its next command
- **THEN** 乙 SHALL still see a `dead:true` failure because its recorded worker generation is stale; it SHALL NOT receive `ok:true` from a silently created fresh page

#### Scenario: Unknown context is not implicitly opened
- **WHEN** the worker receives a navigate/click/type/snapshot command for a context that has no live `BrowserContext`
- **THEN** it SHALL return a distinguishable `dead:true` / unknown-context error and SHALL NOT create a `BrowserContext` implicitly; only an explicit open/retry MAY create it

#### Scenario: Two contexts start the browser at the same time
- **WHEN** 甲 and 乙 issue their first browser commands concurrently and no worker exists yet
- **THEN** exactly one worker/browser generation SHALL be created, both contexts SHALL receive sessions from that generation, and no process handle or generation counter SHALL be read/written outside the lifecycle lock

#### Scenario: Independent of the search tool
- **WHEN** a browser tool is used for a non-search purpose (e.g. fill a form, read a JS page)
- **THEN** it does not require or alter the `web_search` tool or its providers

### Requirement: Stay-hidden default and follow-new-tab (design 甲)
The browser SHALL be headless (`headless=True`), so stay-hidden is a **structural guarantee**: there is no OS window to raise, place, occlude or drift, and the worker SHALL NOT call per-step bring-to-front (there is no raise path at all). The former headed window-placement / DPI / occlusion / re-pin mechanism family (`compute_window_bounds`, `_apply_window_bounds`, `_recheck_window_bounds`, `reconcile_window_bounds`, `real_window_rect`, the DPI-awareness helpers, `_APP_RECT` / `--app-rect`) is REMOVED — headless dissolves that problem class rather than repairing it. The system SHALL implement the mechanisms for `alert`/`confirm` auto-handling, download/permission suppression via a download cancel and Playwright's default auto-denial of permission requests / auto-dismissal of dialogs (no permission is granted; the worker additionally grants NO permissions up front via `grant_permissions([])`), and — per design 甲 (the user-chosen design decision) — SHALL FOLLOW a newly-opened page (a click on a `target=_blank` result / a `window.open` popup) rather than closing it, so the AI reads the real landing page the click produced; the original tab stays open and the AI manages multi-tab via the session (session-close is the fallback). The original "single-tab reuse via an explicit popup/new-tab close handler" is REMOVED by design 甲. Whether, on a triggering page, those mechanisms hold (no dialog, no download/permission granted) is external browser behavior, confirmed by the original change's tasks 1.4 (alert/confirm auto-handling, download denial) and 1.6 (no permission granted on a real HTTPS secure-context page); design 甲's `grant_permissions([])` denies notifications and geolocation up front in the worker record. These denial mechanisms are unchanged by headless.

**The follow of a newly-opened page is bounded by a wait that belongs to that one click, and that wait is counted from the moment the click returns.** The worker SHALL decide the bound BEFORE clicking, by reading the clicked element's target: `target=_blank` and equivalent named / new-window targets get the longer bound (`NEW_TAB_WAIT_SEC`, 5 seconds today), every other click keeps the ordinary bound (`NEW_PAGE_WAIT_SEC`, 1 second today). Both bounds are upper bounds only: the worker proceeds as soon as a new page appears, and SHALL NOT sit out the rest of the bound once a page has appeared. The bound SHALL be counted from after the click call returns — the time the click itself spends waiting for the element SHALL NOT be subtracted from the page wait. A page that registers only after that bound is NOT followed: the click returns its in-place result, and when the pre-click check expected a new page the worker SHALL record on its observability channel that a new tab was expected but not observed (never in the model-visible response, never as a failure). A failure to perform the pre-click check SHALL be treated as "does not open a new page" and SHALL NOT fail the click. The wait obligation above is decided by the clicked element's target attribute alone: a click whose element carries no `target` and opens a window only from the page's own script keeps the ordinary bound — that case is a documented non-goal of this change, not a promise.

#### Scenario: Headless browser exposes no OS window
- **WHEN** the browser worker launches and the agent runs navigates/clicks/types
- **THEN** the browser is launched with `headless=True`, no user-visible OS window is created, and no window-placement / DPI / occlusion / re-pin code runs; a source scan SHALL find `headless=True` in the worker launch and SHALL NOT find a bring-to-front call, and the removed placement family SHALL NOT be present

#### Scenario: Clicking a result follows the page it opens
- **WHEN** the agent clicks a result link that opens a new tab (`target=_blank`) or a `window.open` popup
- **THEN** the tool SHALL FOLLOW that newly-opened page (make it the active page, wait for it to load, snapshot it) so the AI reads the real target page, provided the page registers within the bound that belongs to that click (the longer bound when the pre-click check judged the click opens a new page); the original tab stays open; the tool records the browser-opened / adopted-tab counts as observable. This is design 甲 — the original single-tab close (which dropped the landing page) is removed.

#### Scenario: A page that opens while the click is still running is followed without waiting out the bound
- **WHEN** the clicked element carries `target=_blank` / a named target and its new page registers while the click call itself is still running (the ordinary immediate case)
- **THEN** the tool SHALL follow that page and produce a response carrying it, and the click command SHALL return without sitting out the longer bound — the page wait is an upper bound, so a page that has already appeared is never waited for

#### Scenario: The page wait is counted from after the click returns
- **WHEN** the click itself takes noticeable time (the element appears late, the machine is loaded) and the new page registers within the bound measured from the moment the click returned
- **THEN** the tool SHALL still follow that page — the time the click spent waiting for the element SHALL NOT be subtracted from the page wait

#### Scenario: A named-target click gets the longer bound
- **WHEN** the clicked element's target is a name or a new-window target rather than the literal `_blank` (e.g. `target="landing"`)
- **THEN** the pre-click check SHALL judge it as opening a new page and that click SHALL use the longer bound

#### Scenario: A new tab that registers later than the ordinary wait is still followed
- **WHEN** the agent clicks a `target="_blank"` link whose new page registers after the ordinary wait window has already expired (planned deterministic case, task 1.1: the page opens about 1.5s after the click, the ordinary window is 1s, and the longer bound for such a click is 5s)
- **THEN** the tool SHALL follow that page (make it the active page, wait for it to load, snapshot it), so the response carries the landing page rather than the page that was clicked

#### Scenario: An ordinary in-place click pays no extra wait
- **WHEN** the pre-click check judged that this click does NOT open a new page (the element carries no `target=_blank` / named target), and no new page registers
- **THEN** the tool SHALL keep today's ordinary wait window (no additional delay), and the click's response SHALL be produced as it is today. A click that the pre-click check judged as opening a new page is governed by the longer bound instead — it is not this scenario

#### Scenario: A judged new-tab click that opens nothing is recorded, not failed
- **WHEN** the pre-click check concluded the click opens a new page, but the new page does not register within the bound for that click
- **THEN** the tool SHALL still return a successful response for the click (the in-place outcome), and SHALL record on its observability channel that a new tab was expected but not observed

#### Scenario: The pre-click check itself failing never fails the click
- **WHEN** the pre-click check (reading the clicked element's target) cannot be performed, e.g. the selector no longer matches or the element is removed
- **THEN** the tool SHALL proceed with the ordinary wait window as if the element does not open a new page, and SHALL NOT report the click as failed because of the pre-check

#### Scenario: Dialogs are handled, downloads denied, permissions not granted
- **WHEN** a page triggers an alert/confirm, or a download/permission prompt appears
- **THEN** the tool denies downloads by cancelling them, and relies on Playwright's default auto-dismissal of alerts/confirms and auto-denial of permission prompts (plus `grant_permissions([])` so no permission is granted up front); whether no dialog / no download / no permission-grant holds is confirmed by task 1.4 (alert/confirm auto-handling, download denial) and task 1.6 (no permission granted). The tool SHALL NOT grant permission; Playwright's default auto-denial denies permission prompts (confirmed for the notifications path; for geolocation the permission.state stayed 'prompt'/undecided in the task-1.6 measurement, so the no-prompt behavior is not established there — though design 甲's `grant_permissions([])` denies geolocation up front in the worker record).

## REMOVED Requirements

### Requirement: Programmatic control independent of window visibility
**Reason**: headless 浏览器没有 OS 窗口，「最小化/被遮挡时命令是否仍执行」的外部测量前提（task 1.2/1.5 的 headed 窗口实测）整体消失；程序级控制本身保留，由新 Requirement「Headless programmatic execution」承接。
**Migration**: 见 ADDED「Headless programmatic execution」——程序级控制（非屏幕模拟）不变，执行环境从「headed 窗口可能离屏」变为「结构上无窗口」。

### Requirement: Robustness against window close and state divergence
**Reason**: headless 无窗可关、用户不上手操作，「关窗 watchdog」与「用户接管 divergence 信号」的前提消失；进程死亡 watchdog 与行动前重读 snapshot 保留，由新 Requirement「Robustness against process death」承接。
**Migration**: 见 ADDED「Robustness against process death」——关窗检测改进程/会话死亡检测（dead:true 一次 + 显式重开语义不变）；行动前重读实时 snapshot 保留；用户接管 divergence（`_expected_url`/`_expected_content_hash`/`_divergence_note`）删除。

## ADDED Requirements

### Requirement: Headless programmatic execution
The system SHALL drive the headless browser programmatically (via browser-process protocol, not screen-level mouse simulation). Because the browser is headless there is no OS window whose visibility could affect execution: commands SHALL execute and the page state SHALL stay readable regardless of any window state, and no `--disable-backgrounding-occluded-windows`-style flag is needed. The worker SHALL NOT create a user-visible OS window during normal operation.

#### Scenario: Commands execute in a headless browser
- **WHEN** the agent issues navigate/click/type/snapshot against the headless browser
- **THEN** the commands execute in the browser process and the page state is readable programmatically, with no OS window created and no window-visibility dependency

### Requirement: Robustness against process death
The system SHALL recover when the browser process/session dies (a process watchdog detects the death and lets the AI relaunch), and SHALL re-read the live snapshot before acting rather than trusting a prior snapshot. The dead-session detection SHALL surface a detectable failure once (`dead:true`) and let the next command reopen explicitly, never silently acting on a dead browser. The former user-takeover divergence signal is REMOVED: with a headless browser the user does not manually navigate or edit the page, so there is no takeover to detect; page changes come from the AI's own actions and are covered by re-reading the live snapshot.

#### Scenario: Browser process dies mid-task
- **WHEN** the browser process/session dies during a task
- **THEN** the next browser command returns a detectable failure/state and the AI may reopen the session rather than silently acting on a dead browser

#### Scenario: Snapshot is re-read before acting
- **WHEN** the agent acts on a page after a prior step
- **THEN** the tool re-reads the live snapshot rather than trusting a prior snapshot, so the action reflects the current page state

#### Scenario: No user-takeover divergence signal is emitted
- **WHEN** a headless browser session runs successive AI-driven steps
- **THEN** the worker does not emit a user-takeover divergence note (the mechanism is removed); the per-call record carries no `divergent` flag

### Requirement: On-demand page screenshot
The system SHALL expose a `screenshot` worker command and a corresponding sidecar `browser_screenshot` export that captures the active page of a **specified context** as a JPEG image and returns it inline as base64. The export SHALL mirror `browser_snapshot`'s handle routing, worker-lifecycle lock and generation accounting, **with one deliberate semantic difference: it SHALL NOT auto-open a browser session**. It takes the context **handle** (single chat: handle == sessionId; group member: handle == `memberHandle(groupId, memberId)` == `groupId::memberId`), sets the current context, and captures that context's active page, so a screenshot of context 甲 SHALL NOT capture context 乙's page. The handle SHALL be resolved by the core from the RPC input (see web-core-shim) and SHALL NOT be assumed equal to sessionId for group members (a member's sessionId is the group id, whose context never runs browser ops). If the target context has no live browser session — unknown context, dead worker, stale generation, or a registered context that never opened a browser session — the export SHALL return a distinguishable attributable error (`dead:true` / no-session) and SHALL NOT implicitly open a blank session. Screenshot quality, downscale width cap, and panel polling interval SHALL be configuration keys with documented legal ranges (quality 1–100 per the JPEG platform limit; width cap and interval ranges documented in the configuration user-guide); image type is fixed JPEG (an enum choice, not a configured bound). Defaults and ranges SHALL be documented in the configuration user-guide; no hard-coded magic number governs them. The screenshot SHALL be observable via the per-call record channel (command name, context, ok/status, image byte length) and SHALL NOT leak into the model-visible text snapshot. The capture is viewport-only (`full_page=False`); this omission SHALL be disclosed in the user documentation.

#### Scenario: Screenshot captures the specified context's page
- **WHEN** context 甲 (handle H甲) is on page A and context 乙 (handle H乙) is on page B, and a screenshot is requested for 甲 by its handle
- **THEN** the returned image is of page A (甲's active page), not page B, and the per-call record names 甲

#### Scenario: Group member screenshot routes by member handle
- **WHEN** group G member m1 (handle `G::m1`) is on page A and member m2 (handle `G::m2`) is on page B, and a screenshot is requested via `{sessionId: G, groupId: G, memberId: m1}`
- **THEN** the core resolves handle `G::m1` and the returned image is of m1's page A — not m2's page, and not a blank page from the group context G

#### Scenario: Screenshot of a context with no live browser session fails visibly
- **WHEN** a screenshot is requested for a context with no live browser session (an unknown/dead context, or a registered context that never opened a browser session, such as the group context G itself)
- **THEN** it returns a distinguishable `dead:true` / no-session attributable error and does NOT implicitly open a blank session

#### Scenario: Screenshot dimensions and quality are configurable within ranges
- **WHEN** the screenshot configuration keys are set within their legal ranges
- **THEN** the captured image honors the configured quality and downscale width cap; the defaults and legal ranges are present in the configuration user-guide; an out-of-range value falls back to the default; no hard-coded magic number governs them

#### Scenario: Screenshot stays out of the model's text content
- **WHEN** a screenshot is captured
- **THEN** the base64 image is returned on the screenshot response and recorded on the observability channel, and the model-visible text snapshot of navigate/click/type/snapshot carries no image data