# browser-tool

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-7c210f026f06cb7e.340f16964a4b2c12 Agent navigates and interacts across steps

**Independent agent-driven browser** · 主规格

- **WHEN** the agent issues successive browser commands (`browser_navigate`, `browser_click`, `browser_type`) in one task
- **THEN** they operate on the same persistent browser session, and the prior step's state carries to the next

### S-55f376776df641c8.ee484c724ea2ea41 Two contexts do not share a browser session

**Independent agent-driven browser** · 主规格

- **WHEN** context 甲 navigates to page A and context 乙 then navigates to page B
- **THEN** 乙's navigation SHALL NOT move 甲's page; a `browser_snapshot` from 甲 SHALL still read page A

### S-d05342967ec27ffb.62ae6d4078dc177a Two contexts share one browser process

**Independent agent-driven browser** · 主规格

- **WHEN** the worker has contexts for 甲 and 乙 and reports `stats`
- **THEN** the reported browser process identifier SHALL be the same for both, and the context count SHALL be 2; a second `chromium.launch()` for 乙 SHALL make this fail

### S-9ebbe86771dae850.f779cc7f2a15cd17 A closed window is reported once per context

**Independent agent-driven browser** · 主规格

- **WHEN** the shared browser worker dies while both context 甲 and context 乙 have a session
- **THEN** each of 甲 and 乙 SHALL receive a detectable failure saying its session is gone before **that context** is allowed to continue; one context may report and reopen before the other calls again, but no context may skip its own failure

### S-920fea2b6d1e7725.9a3299c262b12b24 Another context restarts the worker first

**Independent agent-driven browser** · 主规格

- **WHEN** the worker has died, context 甲 reports the death and successfully reopens the worker, and only then context 乙 issues its next command
- **THEN** 乙 SHALL still see a `dead:true` failure because its recorded worker generation is stale; it SHALL NOT receive `ok:true` from a silently created fresh page

### S-883f963f2a4903b6.d91567ffad01f5b0 Unknown context is not implicitly opened

**Independent agent-driven browser** · 主规格

- **WHEN** the worker receives a navigate/click/type/snapshot command for a context that has no live `BrowserContext`
- **THEN** it SHALL return a distinguishable `dead:true` / unknown-context error and SHALL NOT create a `BrowserContext` implicitly; only an explicit open/retry MAY create it

### S-d8ec2f0f8c5d1ff1.a69cd9eb074e39e5 Two contexts start the browser at the same time

**Independent agent-driven browser** · 主规格

- **WHEN** 甲 and 乙 issue their first browser commands concurrently and no worker exists yet
- **THEN** exactly one worker/browser generation SHALL be created, both contexts SHALL receive sessions from that generation, and no process handle or generation counter SHALL be read/written outside the lifecycle lock

### S-1f34f1de57ca7304.e50f093b4ab16ac5 Independent of the search tool

**Independent agent-driven browser** · 主规格

- **WHEN** a browser tool is used for a non-search purpose (e.g. fill a form, read a JS page)
- **THEN** it does not require or alter the `web_search` tool or its providers

### S-4f60fb1bd2384f46.faceb2cdf817f9fc Text snapshot returned per step

**Text snapshot for a non-multimodal model** · 主规格

- **WHEN** the agent takes a snapshot of a text-bearing page
- **THEN** the tool returns the page's readable text (not a raw image), bounded to control context cost

### S-d852d7ed51e6f6fb.e545ff1db3f1685f The expected-but-not-observed flag is per call and stays out of the model's content

**Text snapshot for a non-multimodal model** · 主规格

- **WHEN** a click is judged as opening a new page and no new page registers within its bound, and then a later ordinary click runs in the same worker session
- **THEN** the first click's record carries the flag as true, the later click's record carries it as false (it does not persist), and neither click's model-visible response contains the flag or any other observability key (the response's key set equals its documented allow set)

### S-5ef8fdded684f4ef.e86aeff2e8827839 A counter that is structurally always zero is not usable evidence

**Text snapshot for a non-multimodal model** · 主规格

- **WHEN** a reader of the per-call record wants to prove that no bring-to-front happened
- **THEN** the bring-to-front and popup-closed counters SHALL NOT be treated as that evidence (they have no writer and read 0 unconditionally); the enforceable guard is the source scan described above

### S-209bd5b01604a605.a8cbad375007177c Headless browser exposes no OS window

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the browser worker launches and the agent runs navigates/clicks/types
- **THEN** the browser is launched with `headless=True`, no user-visible OS window is created, and no window-placement / DPI / occlusion / re-pin code runs; a source scan SHALL find `headless=True` in the worker launch and SHALL NOT find a bring-to-front call, and the removed placement family SHALL NOT be present

### S-443925e34a739953.1f57596334ed26eb Clicking a result follows the page it opens

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the agent clicks a result link that opens a new tab (`target=_blank`) or a `window.open` popup
- **THEN** the tool SHALL FOLLOW that newly-opened page (make it the active page, wait for it to load, snapshot it) so the AI reads the real target page, provided the page registers within the bound that belongs to that click (the longer bound when the pre-click check judged the click opens a new page); the original tab stays open; the tool records the browser-opened / adopted-tab counts as observable. This is design 甲 — the original single-tab close (which dropped the landing page) is removed.

### S-7408c20aaf8f1557.62a02a1077dab270 A page that opens while the click is still running is followed without waiting out the bound

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the clicked element carries `target=_blank` / a named target and its new page registers while the click call itself is still running (the ordinary immediate case)
- **THEN** the tool SHALL follow that page and produce a response carrying it, and the click command SHALL return without sitting out the longer bound — the page wait is an upper bound, so a page that has already appeared is never waited for

### S-19738b419ca2b192.6dab48c1ccb85a2c The page wait is counted from after the click returns

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the click itself takes noticeable time (the element appears late, the machine is loaded) and the new page registers within the bound measured from the moment the click returned
- **THEN** the tool SHALL still follow that page — the time the click spent waiting for the element SHALL NOT be subtracted from the page wait

### S-e989b46fa28dd21e.d5dcfd4269df6ff7 A named-target click gets the longer bound

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the clicked element's target is a name or a new-window target rather than the literal `_blank` (e.g. `target="landing"`)
- **THEN** the pre-click check SHALL judge it as opening a new page and that click SHALL use the longer bound

### S-7250909a46bf19e1.7829c5382998f18b A new tab that registers later than the ordinary wait is still followed

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the agent clicks a `target="_blank"` link whose new page registers after the ordinary wait window has already expired (planned deterministic case, task 1.1: the page opens about 1.5s after the click, the ordinary window is 1s, and the longer bound for such a click is 5s)
- **THEN** the tool SHALL follow that page (make it the active page, wait for it to load, snapshot it), so the response carries the landing page rather than the page that was clicked

### S-72ca5b623eba1b79.050f65337288c091 An ordinary in-place click pays no extra wait

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the pre-click check judged that this click does NOT open a new page (the element carries no `target=_blank` / named target), and no new page registers
- **THEN** the tool SHALL keep today's ordinary wait window (no additional delay), and the click's response SHALL be produced as it is today. A click that the pre-click check judged as opening a new page is governed by the longer bound instead — it is not this scenario

### S-8a07be8b10b14b98.95736fb3ad4d8cab A judged new-tab click that opens nothing is recorded, not failed

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the pre-click check concluded the click opens a new page, but the new page does not register within the bound for that click
- **THEN** the tool SHALL still return a successful response for the click (the in-place outcome), and SHALL record on its observability channel that a new tab was expected but not observed

### S-320aa67547f766fd.beb7c7d59f91c0c4 The pre-click check itself failing never fails the click

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** the pre-click check (reading the clicked element's target) cannot be performed, e.g. the selector no longer matches or the element is removed
- **THEN** the tool SHALL proceed with the ordinary wait window as if the element does not open a new page, and SHALL NOT report the click as failed because of the pre-check

### S-58a333788e01a32c.5cd7d0310557c119 Dialogs are handled, downloads denied, permissions not granted

**Stay-hidden default and follow-new-tab (design 甲)** · 主规格

- **WHEN** a page triggers an alert/confirm, or a download/permission prompt appears
- **THEN** the tool denies downloads by cancelling them, and relies on Playwright's default auto-dismissal of alerts/confirms and auto-denial of permission prompts (plus `grant_permissions([])` so no permission is granted up front); whether no dialog / no download / no permission-grant holds is confirmed by task 1.4 (alert/confirm auto-handling, download denial) and task 1.6 (no permission granted). The tool SHALL NOT grant permission; Playwright's default auto-denial denies permission prompts (confirmed for the notifications path; for geolocation the permission.state stayed 'prompt'/undecided in the task-1.6 measurement, so the no-prompt behavior is not established there — though design 甲's `grant_permissions([])` denies geolocation up front in the worker record).

### S-253dccb093ae70f1.1ea9daf46777dc6e Browser stack unavailable

**Graceful degradation / declaration gating** · 主规格

- **WHEN** Playwright/Edge is not present at runtime
- **THEN** the browser tool is not advertised (or returns a readable "browser unavailable" error), rather than pretending to browse

### S-4ff17d01c4668687.a5ca6299fd84afbd Commands execute in a headless browser

**Headless programmatic execution** · 主规格

- **WHEN** the agent issues navigate/click/type/snapshot against the headless browser
- **THEN** the commands execute in the browser process and the page state is readable programmatically, with no OS window created and no window-visibility dependency

### S-5117193592a17009.d8880109820f28fe Browser process dies mid-task

**Robustness against process death** · 主规格

- **WHEN** the browser process/session dies during a task
- **THEN** the next browser command returns a detectable failure/state and the AI may reopen the session rather than silently acting on a dead browser

### S-7071386809f4b5a3.11a972534babf75e Snapshot is re-read before acting

**Robustness against process death** · 主规格

- **WHEN** the agent acts on a page after a prior step
- **THEN** the tool re-reads the live snapshot rather than trusting a prior snapshot, so the action reflects the current page state

### S-161b3e10b13f13a8.a4bd8bde71a31779 No user-takeover divergence signal is emitted

**Robustness against process death** · 主规格

- **WHEN** a headless browser session runs successive AI-driven steps
- **THEN** the worker does not emit a user-takeover divergence note (the mechanism is removed); the per-call record carries no `divergent` flag

### S-fa34e5130a391252.eeff848d4f9f95d5 Screenshot captures the specified context's page

**On-demand page screenshot** · 主规格

- **WHEN** context 甲 (handle H甲) is on page A and context 乙 (handle H乙) is on page B, and a screenshot is requested for 甲 by its handle
- **THEN** the returned image is of page A (甲's active page), not page B, and the per-call record names 甲

### S-f85a686dbaa4308a.7818b9caf4ef0463 Group member screenshot routes by member handle

**On-demand page screenshot** · 主规格

- **WHEN** group G member m1 (handle `G::m1`) is on page A and member m2 (handle `G::m2`) is on page B, and a screenshot is requested via `{sessionId: G, groupId: G, memberId: m1}`
- **THEN** the core resolves handle `G::m1` and the returned image is of m1's page A — not m2's page, and not a blank page from the group context G

### S-9d85f10fc1f74869.dd41afb765abb532 Screenshot of a context with no live browser session fails visibly

**On-demand page screenshot** · 主规格

- **WHEN** a screenshot is requested for a context with no live browser session (an unknown/dead context, or a registered context that never opened a browser session, such as the group context G itself)
- **THEN** it returns a distinguishable `dead:true` / no-session attributable error and does NOT implicitly open a blank session

### S-c8eaf16bd0c2abc0.6702fdeaf34f0ab7 Screenshot dimensions and quality are configurable within ranges

**On-demand page screenshot** · 主规格

- **WHEN** the screenshot configuration keys are set within their legal ranges
- **THEN** the captured image honors the configured quality and downscale width cap; the defaults and legal ranges are present in the configuration user-guide; an out-of-range value falls back to the default; no hard-coded magic number governs them

### S-6f8afa636cf054ff.4f985a94a49e024b Screenshot stays out of the model's text content

**On-demand page screenshot** · 主规格

- **WHEN** a screenshot is captured
- **THEN** the base64 image is returned on the screenshot response and recorded on the observability channel, and the model-visible text snapshot of navigate/click/type/snapshot carries no image data

### S-d6968f6491e7f972.bf46d24100678a9d Stopping a hung browser worker does not deadlock

**Deadlock-free worker teardown and scoped handle inheritance** · 主规格

- **WHEN** the browser worker process hangs and fails to close stderr upon stdin EOF and `stop_worker()` is invoked
- **THEN** the worker and its descendant processes are terminated before `g_stderr_thread.join()` is called, so teardown completes promptly without deadlocking.
