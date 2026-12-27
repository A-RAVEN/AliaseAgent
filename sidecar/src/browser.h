#ifndef BROWSER_H
#define BROWSER_H

#include <string>
#include <vector>

namespace context {
class Context;
}

// ============================================================================
// browser — a persistent Playwright-HEADLESS browser tool
//
// The browser worker (scripts/browser_worker.py) is a LONG-LIVED subprocess:
// it is spawned once and kept alive across many FFI calls so an agent can drive
// multi-step browsing (navigate -> click -> type -> snapshot) within one task.
// Unlike the one-shot subprocess::run used by web_fetch, these functions manage
// a persistent process with per-command stdin/stdout JSON.
//
// The browser is HEADLESS (change browser-headless-panel): there is no OS window,
// so "placement / occlusion / DPI / drift" does not exist as a problem class (the
// former window-geometry family and --app-rect are removed). Data loss is guarded
// by the same mechanisms as before: downloads are cancelled, permissions are never
// granted. Per design 甲 (follow new tab): it does NOT close popups/new tabs — a
// click on a target=_blank result / window.open popup is FOLLOWED (the new page
// becomes the active page, so the AI reads the real landing page) and multi-tab is
// expected; the original tab stays open and the AI manages the session. When the
// browser dies the process watchdog surfaces a detectable failure once (never
// hides it) and the AI reopens it explicitly on the next command.
//
// Availability is gated on Playwright + a usable Edge/Chromium (browser_available);
// when unavailable the tool returns a readable error rather than silently
// substituting a placeholder (graceful degradation).
// ============================================================================

namespace browser {

/// Probe whether the browser stack is present (Playwright + Edge/Chromium).
/// One-shot: spawns browser_worker.py with {"cmd":"available"}, which exits
/// after responding. Returns JSON: {"ok":true,"available":bool,...}
///                              or {"ok":false,"error":"..."}
std::string browser_available();

/// Map a browser tool call to its worker command and run it on the persistent
/// session. `request_json` carries only the tool-specific parameters:
///   navigate: {"url":"..."}
///   click:    {"selector":"..."}
///   type:     {"selector":"...","text":"..."}
///   snapshot: {}
/// Returns the worker's response JSON (model-visible snapshot, counters logged
/// to sidecar.log OUTSIDE the text).
std::string browser_navigate(const std::string& request_json);
std::string browser_click(const std::string& request_json);
std::string browser_type(const std::string& request_json);
std::string browser_snapshot(const std::string& request_json);

/// Capture the active page of the CONTEXT THIS THREAD IS BOUND TO as an inline
/// base64 JPEG (change browser-headless-panel). `request_json` may carry
/// {"quality":1..100,"maxWidth":N}; omitted values are left to the worker/platform.
///
/// Routing / worker-lifecycle lock / generation accounting mirror
/// browser_snapshot, with ONE deliberate semantic difference: it NEVER auto-opens
/// a browser session. A context with no live session (never opened / dead worker /
/// stale generation) gets a distinguishable {"ok":false,"dead":true,
/// "code":"no_session",...} error instead of an implicitly opened blank page.
std::string browser_screenshot(const std::string& request_json);

/// Test hook: tear down the persistent worker and reset session state so a test
/// can deterministically exercise the watchdog "dead once then explicit reopen"
/// path (a dead worker must surface dead:true once, not silently restart).
///   was_started=false -> fresh state (next op is a session startup).
///   was_started=true  -> session HAD started then died (next op is a dead-detection).
void reset_session(bool was_started = false);

/// Test hook (change browser-headless-panel D7): run the orphan sweep that
/// stop_worker uses against `root_pid`'s descendant tree and return how many
/// processes it terminated. Lets a test prove the in_job=false cleanup path on a
/// machine where AssignProcessToJobObject happens to succeed (where closing the
/// job would otherwise mask whether the sweep itself works).
int sweep_descendants_for_tests(unsigned long root_pid);

/// Test hook: start a custom child process under the persistent worker's pipe
/// & stderr drain setup and verify stop_worker() terminates it before joining
/// stderr (proving a hung child that ignores stdin EOF cannot deadlock teardown).
bool stop_hung_child_for_tests(const std::vector<std::string>& argv);

/// Dispose hook (change add-context-handles): close `ctx`'s browser session.
/// If the worker is already dead, only local state is cleared -- cleanup never
/// starts a new worker just to close a page that is already gone.
void close_context(context::Context& ctx);

} // namespace browser

#endif // BROWSER_H
