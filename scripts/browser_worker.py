"""browser_worker.py - Playwright headless browser worker for AliasAgent.

Persistent stdin/stdout JSON-line worker, mirroring scripts/fetch_worker.py's
subprocess protocol but LONG-LIVED: it reads many commands over time and keeps
one headless browser session alive across them (multi-step agent driving).

Protocol
--------
stdin (one JSON command per line):
  {"cmd":"open"}                                   # start session (create browser+page)
  {"cmd":"relaunch"}                               # AI-explicit reopen: kill + recreate
  {"cmd":"navigate","url":"..."}                   # navigate, return snapshot
  {"cmd":"click","selector":"..."}                 # click, return snapshot
  {"cmd":"type","selector":"...","text":"..."}     # fill a field, return snapshot
  {"cmd":"snapshot"}                               # re-read CURRENT page, return snapshot
  {"cmd":"screenshot","quality":N,"maxWidth":M}    # JPEG of the active page, base64 inline
  {"cmd":"available"}                              # probe Playwright+Edge; respond then EXIT

stdout (one JSON object per command - model-visible ONLY, no counters):
  {"ok":true,"url":"...","title":"...","snapshot":"...","snapshot_len":N,"truncated":bool}
  {"ok":false,"error":"...","dead":bool,"needs_relaunch":bool}

stderr (a machine-readable observability record PER call, routed to sidecar.log
by the C++ sidecar for test attribution - deliberately NOT in the model-visible
snapshot text):
  browser-record: {json}

The browser is HEADLESS (headless=True, change browser-headless-panel): there
is no OS window at all, so stay-hidden is structural (the worker never calls
bring_to_front and there is no raise path). It is driven programmatically
(never via screen-level mouse simulation). Design 甲 (follow
new tab): a click on a target=_blank result / window.open popup is FOLLOWED, not
closed — the newly-opened page becomes the active page (the AI reads the real
landing page), the original tab stays open, and the AI manages multi-tab via the
session. Permission requests are denied up front (grant_permissions([])).

NOTE: no non-ASCII in any RUNTIME string (the JSON pipe must stay byte-safe). The
file's comments/docstrings do contain a few non-ASCII characters (~54 bytes: em
dashes, the design name in CJK); an earlier revision of this note claimed the file
was "ASCII-only", which was simply false -- corrected by the round-10 review. The
worker must produce a UTF-8 byte stream on
stdout/stderr regardless of the Windows console/locale, so it reconfigure()s its
streams to UTF-8 at startup (a mojibake em-dash in a decoded locale would corrupt
the JSON pipe otherwise).
"""

import sys
import os
import json
import base64
import traceback

try:
    from playwright.sync_api import sync_playwright, TimeoutError as PWTimeout
except Exception:  # pragma: no cover - import failure is probed via `available`
    sync_playwright = None
    PWTimeout = Exception


def _log(msg: str) -> None:
    """Diagnostic logging to stderr - captured by C++ sidecar into sidecar.log."""
    print(f"WORKER: {msg}", file=sys.stderr, flush=True)


# Length cap for the model-visible text snapshot (context-cost control).
MAX_SNAPSHOT_CHARS = 12000
# Per-command timeout for browser operations (seconds).
OP_TIMEOUT_SEC = 30.0
# Bounded per-channel launch timeout for the availability probe (seconds). The
# probe cold-launches a headless Edge; bounding it keeps the probe fast-fail and
# stops one slow channel from consuming the C++ probe's whole per-attempt budget
# (12.2). Generous vs the ~1.5s idle probe, so a real slow cold-start is not a
# false "no channel"; the C++ side retries the whole probe if it still times out.
PROBE_LAUNCH_TIMEOUT_SEC = 25.0
# Channel-probe retries inside a single `available` call: a load-induced slow
# cold-launch (the 12.2 target) is ridden out by re-trying before we ever report
# "no usable Edge/Chromium", so a transient spike does not become available:false.
PROBE_ATTEMPTS = 2
# Design 甲 (follow new tab): how long to wait, after a click, for a target=_blank
# tab / window.open popup to register before deciding the click navigated in-place.
# Measured on the local HTTP helper + the real worker: a tab-opening click's Page
# event registers in ~0.16-0.36s (the event precedes the target's content load —
# that load is handled separately by _wait_for_page_ready). We wait 1.0s — a ~2-6x
# margin over the worst measured case — so a real popup is never missed, while an
# in-place click pays only 1s wait instead of a longer stall.
#
# The wait is an UPPER bound counted from AFTER the click returns, and a page that
# registered DURING the click costs no wait at all (the page handler already
# recorded it — see _handle_click and _take_opened_page).
NEW_PAGE_WAIT_SEC = 1.0
# The longer bound for a click whose element declares a new-window target
# (target=_blank / a named target), decided BEFORE the click by _click_opens_new_page.
# Only those clicks pay it, so the higher cost lands on the operation that actually
# opens a page instead of on every click. A full-suite run showed the ordinary 1.0s
# bound being missed under load; the 1.5s case is the deterministic reproduction,
# and task 5.1 probes a 3s case to give this bound a measured lower edge.
NEW_TAB_WAIT_SEC = 5.0


def _downscale_jpeg(data, max_width, quality):
    """Downscale a JPEG to at most `max_width` pixels wide.

    Returns (bytes, (width, height) | None, skipped: bool). Only ever SHRINKS
    (an image already within the cap is returned untouched, which also means the
    default max_width equal to the viewport width costs nothing).

    Pillow is NOT a new dependency: it is a hard requirement of `crawl4ai` in
    scripts/requirements.txt (measured: crawl4ai 0.9.2 requires pillow>=10.4).
    If it is somehow missing, the caller gets the original bytes back with
    skipped=True — logged here and recorded on the observability channel, so a
    cap violation is VISIBLE, never a silent degradation.
    """
    try:
        from io import BytesIO
        from PIL import Image
    except Exception as e:  # pragma: no cover - supported install has Pillow
        _log(f"screenshot: downscale skipped (Pillow unavailable: {e}); "
             "returning the full-width image")
        return data, None, True
    try:
        with Image.open(BytesIO(data)) as img:
            width, height = img.width, img.height
            if width <= max_width:
                return data, (width, height), False
            new_height = max(1, int(round(height * max_width / float(width))))
            resized = img.resize((max_width, new_height), Image.LANCZOS)
            out = BytesIO()
            if quality is None:
                # No explicit quality was supplied (protocol misuse; the Dart
                # side always resolves the config default first): let Pillow use
                # its own JPEG default rather than inventing a product number.
                resized.save(out, format="JPEG")
            else:
                resized.save(out, format="JPEG", quality=quality)
            return out.getvalue(), (max_width, new_height), False
    except Exception as e:
        _log(f"screenshot: downscale failed ({e}); returning the full-width image")
        return data, None, True


def _descendant_processes(max_depth=4) -> "list":
    """PIDs of processes DESCENDING from this one (Windows only; [] elsewhere)."""
    if os.name != "nt":
        return []
    import ctypes
    from ctypes import wintypes
    TH32CS_SNAPPROCESS = 0x00000002

    class PROCESSENTRY32(ctypes.Structure):
        _fields_ = [
            ("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD),
            ("th32ProcessID", wintypes.DWORD),
            ("th32DefaultHeapID", ctypes.POINTER(ctypes.c_ulong)),
            ("th32ModuleID", wintypes.DWORD), ("cntThreads", wintypes.DWORD),
            ("th32ParentProcessID", wintypes.DWORD),
            ("pcPriClassBase", ctypes.c_long), ("dwFlags", wintypes.DWORD),
            ("szExeFile", ctypes.c_char * 260),
        ]

    k = ctypes.windll.kernel32
    snap = k.CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
    children = {}
    try:
        e = PROCESSENTRY32()
        e.dwSize = ctypes.sizeof(PROCESSENTRY32)
        ok = k.Process32First(snap, ctypes.byref(e))
        while ok:
            children.setdefault(int(e.th32ParentProcessID), []).append(
                int(e.th32ProcessID))
            ok = k.Process32Next(snap, ctypes.byref(e))
    except Exception as e:
        _log(f"process tree scan failed: {e}")
    finally:
        try:
            k.CloseHandle(snap)
        except Exception:
            pass

    out = []
    frontier = [os.getpid()]
    for _ in range(max(1, max_depth)):
        nxt = []
        for p in frontier:
            for c in children.get(p, []):
                if c not in out:
                    out.append(c)
                    nxt.append(c)
        if not nxt:
            break
        frontier = nxt
    return out


def _process_image_name(pid) -> str:
    """Executable path of `pid` ("" when it cannot be queried)."""
    if os.name != "nt":
        return ""
    import ctypes
    from ctypes import wintypes
    PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
    k = ctypes.windll.kernel32
    handle = k.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, int(pid))
    if not handle:
        return ""
    try:
        size = wintypes.DWORD(32768)
        buf = ctypes.create_unicode_buffer(size.value)
        if k.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size)):
            return buf.value
        return ""
    except Exception:
        return ""
    finally:
        try:
            k.CloseHandle(handle)
        except Exception:
            pass


def _browser_process_pid() -> int:
    """PID of the browser process descending from this worker (0 when unknown).

    Playwright launches a driver that launches the real browser, so the browser
    is a grandchild. The browser is identified by its executable name; `stats`
    reports this id so a test can prove two contexts share ONE process.
    """
    for pid in _descendant_processes():
        name = os.path.basename(_process_image_name(pid)).lower()
        if name in ("msedge.exe", "chrome.exe"):
            return int(pid)
    return 0


class BrowserHost:
    """The single HEADLESS browser process shared by every context.

    Playwright may only launch ONE browser per worker (chromium.launch() once);
    every context then gets its own `BrowserContext` inside it. Launching a
    browser per context is forbidden by the spec -- that would waste one Edge
    process per context.

    The host also exposes the browser process identifier (`stats`) so a test can
    prove two contexts share one process instead of trusting the code comment.
    """

    def __init__(self) -> None:
        self._pw = None
        self._browser = None
        self._channel = None
        self._pid = 0

    def start_playwright(self) -> bool:
        if self._pw is not None:
            return True
        if sync_playwright is None:
            return False
        try:
            self._pw = sync_playwright().start()
            return True
        except Exception as e:
            _log(f"failed to start playwright: {e}")
            self._pw = None
            return False

    def browser(self):
        return self._browser

    def launch(self) -> "str | None":
        """Launch the browser if it is not alive. Returns an error string or None.

        An already-connected browser is REUSED: that is what makes two contexts
        share one process. Only an explicit open after a dead browser relaunches.
        """
        if self._browser is not None and self._browser.is_connected():
            return None
        self.close_browser()
        if not self.start_playwright():
            return "playwright unavailable"
        if self._channel is None:
            self._channel = BrowserSession._probe_channel(self._pw)
        if self._channel is None:
            return "no usable Edge/Chromium found (tried msedge, chrome)"
        try:
            # change browser-headless-panel：浏览器整体转 headless —— 没有 OS 窗口，
            # 「放置 / 遮挡 / DPI / 漂移」整个问题类结构上不存在（放置族已删）。
            self._browser = self._pw.chromium.launch(
                channel=self._channel, headless=True, timeout=OP_TIMEOUT_SEC * 1000)
        except Exception as e:
            _log(f"launch failed: {e}")
            self._browser = None
            return f"browser launch failed: {e}"
        self._pid = _browser_process_pid()
        _log(f"browser launched (browser_pid={self._pid})")
        return None

    def close_browser(self) -> None:
        if self._browser is not None:
            try:
                self._browser.close()
            except Exception:
                pass
        self._browser = None
        self._pid = 0

    def browser_pid(self) -> int:
        if self._browser is None or not self._browser.is_connected():
            return 0
        if self._pid == 0:
            self._pid = _browser_process_pid()
        return self._pid

    def context_count(self) -> int:
        if self._browser is None:
            return 0
        try:
            return len(self._browser.contexts)
        except Exception:
            return 0

    def shutdown(self) -> None:
        self.close_browser()
        if self._pw is not None:
            try:
                self._pw.stop()
            except Exception:
                pass
            self._pw = None


class BrowserSession:
    """One context's browser session: its own BrowserContext + active page.

    The browser PROCESS is shared (see BrowserHost); everything that isolates a
    context (cookies, storage, pages) lives in this context-only object.
    """

    def __init__(self, host: BrowserHost, ctx: str) -> None:
        self._host = host
        self._ctx = ctx
        self._context = None
        self._page = None
        self._ever_started = False
        # Tool-emitted counters (kept OUT of the model-visible snapshot text).
        # VACUITY, disclosed (round-10 review): _raise_count and _popup_closed have
        # NO writer anywhere in this file -- they are initialised here and read into
        # every record -- so both are structurally always 0. They are tripwires
        # only. The enforceable stay-hidden guard lives in
        # test/integration/browser_worker_test.dart and is TWO checks (round-11
        # review corrected this wording): 6 bring-to-front APIs are scanned across
        # every .cpp/.h in sidecar/src, and this script is scanned for a
        # bring-to-front call of its own. (Do not spell that call out literally in
        # this file: the scan is a substring check and a comment would trip it --
        # observed by the writer of this line while running the suite.)
        # _popup_closed is additionally dead under design 甲, which FOLLOWS
        # browser-opened pages instead of closing them (see _install_page_handler).
        self._raise_count = 0
        self._popup_closed = 0
        self._download_denied = 0
        self._permission_denied = 0
        # Design 甲 (follow new tab) counters: _browser_opened counts every page
        # the BROWSER opened (window.open / target=_blank); _adopted_tabs counts
        # how many of those the worker then FOLLOWED after a click.
        self._browser_opened = 0
        self._adopted_tabs = 0
        # Pages the browser opened WHILE a click was in flight, in the order the
        # page handler saw them. Collected only between `_collect_opened_pages =
        # True` (set for the duration of one click) and cleared at the start of
        # each click, so a page opened by a relaunch is never mistaken for this
        # click's popup. (Headless: no user can click in a visible window — that
        # source of stray pages is structurally gone.)
        self._opened_pages = []
        self._collect_opened_pages = False
        # Per-call observability: set when a click was judged to open a new page but
        # no page registered within that click's bound. Reset before every command
        # (see the dispatch loop) so it never describes more than the current call.
        self._expected_new_tab_unfulfilled = False
        # Best-effort permission states read per step (observability only).
        self._last_permissions = {}
        # After returning a "dead" error once, the next command is allowed to
        # reopen (AI-explicit reopen). Without this a dead session would never
        # admit it, and without arming it a dead session would be silently
        # recreated (hiding the failure).
        self._reopen_armed = False
        # Set by _handle_screenshot when the configured width cap could NOT be
        # honored (Pillow absent / resize failed). Observability only — kept off
        # the response so its shape stays the documented one.
        self._screenshot_downscale_skipped = False

    # -- browser lifecycle ---------------------------------------------------

    @staticmethod
    def _probe_channel(pw) -> "str | None":
        """Return the first usable channel, or None. Headless probe so the
        availability probe never flashes a window on the user's screen."""
        for ch in ("msedge", "chrome"):
            try:
                b = pw.chromium.launch(channel=ch, headless=True,
                                       timeout=PROBE_LAUNCH_TIMEOUT_SEC * 1000)
                b.close()
                return ch
            except Exception:
                continue
        return None

    def _launch_browser(self) -> "str | None":
        """(Re)create THIS context's BrowserContext inside the shared browser.

        The browser process itself is launched at most once by BrowserHost; two
        contexts therefore share one Edge process, which is exactly what the
        spec requires (one chromium.launch(), one BrowserContext per context).
        """
        self._ever_started = True
        self._teardown()
        self._reopen_armed = False

        err = self._host.launch()
        if err is not None:
            return err

        try:
            # accept_downloads=True so we can observe and cancel (deny) them via
            # the download handler — a cancelled download never persists a file
            # (spike 1.4 confirmed dl.cancel() leaves no file on disk). This makes
            # download denial observable in the per-call record.
            self._context = self._host.browser().new_context(accept_downloads=True)
            self._context.on("download", self._on_download)
            # Design 甲 (follow new tab): grant NO permissions up front so a page
            # that triggers a permission prompt (e.g. Bing's
            # edge://permission-request-dialog/) is auto-denied rather than
            # blocking the adopted tab's navigation (spike 2026-09-08 confirmed
            # grant_permissions([]) removes that dialog). Empty grant list = nothing
            # granted = requests auto-denied.
            try:
                self._context.grant_permissions([])
            except Exception as e:
                _log(f"grant_permissions([]) failed (best-effort): {e}")
            # A fresh browser session starts single-tab: the MAIN page is created
            # programmatically and the page handler is installed AFTER it, so the
            # main page's own creation never reaches the handler. Any page the
            # BROWSER opens from now on (window.open / target=_blank) is handled
            # by _install_page_handler.
            self._page = self._context.new_page()
            self._install_page_handler()
            return None
        except Exception as e:
            _log(f"context open failed: {e}")
            self._teardown()
            return f"browser context failed: {e}"

    def _install_page_handler(self) -> None:
        def on_page(page) -> None:
            # Design 甲 (follow new tab): the worker does NOT close browser-opened
            # pages (a target=_blank result / window.open popup) — the AI reads the
            # real landing page a click produced. Two separate jobs live around this
            # handler:
            #   • RECORD (here): while a click is in flight, put the page on the
            #     session's _opened_pages list. That list is how _handle_click finds
            #     a page that registered DURING the click: its event is already
            #     flushed by the time page.click() returns, so a waiter attached
            #     afterwards would never see it (and would sit out the whole window).
            #   • FOLLOW (in _handle_click): take that page, make it the active page,
            #     wait for it to load and snapshot it; _adopted_tabs counts those.
            # The COUNT below (_browser_opened) is observability only, and counts
            # only pages with a real opener (window.open / target=_blank): a
            # programmatic context.new_page() — the initial page OR a recreated main
            # page — has a null opener (verified). The RECORD above must NOT reuse
            # that filter: a rel=noopener popup has a null opener too, and it is
            # still a browser-opened page the AI must be able to read.
            if self._page is not None and page is self._page:
                return
            if self._collect_opened_pages:
                self._opened_pages.append(page)
            try:
                if page.opener() is None:
                    return
                self._browser_opened += 1
                _log(f"browser-opened page counted (opened={self._browser_opened})")
            except Exception:
                pass

        self._context.on("page", on_page)

    def _take_opened_page(self):
        """First still-open page the browser opened during the current click."""
        while self._opened_pages:
            candidate = self._opened_pages.pop(0)
            try:
                if not candidate.is_closed():
                    return candidate
            except Exception:
                continue
        return None

    # Stay-hidden guarantee: this worker NEVER calls bring_to_front (there is no
    # raise path at all), so _raise_count is legitimately 0. The regression guard
    # lives in the worker test, which scans this source file and fails if any
    # `bring_to_front(` call appears — catching the natural way a future raise
    # would be added. A counter alone is vacuous here (no raise ever happens), so
    # it is the source-level guard that makes the guarantee enforceable.

    def _on_download(self, download) -> None:
        """Cancel (deny) any download so no file persists (observable denial)."""
        try:
            download.cancel()
            self._download_denied += 1
            _log(f"download denied: {download.suggested_filename}")
        except Exception:
            pass

    def _teardown(self) -> None:
        """Close THIS context only. The shared browser process stays alive."""
        try:
            if self._context is not None:
                self._context.close()
        except Exception:
            pass
        self._context = None
        self._page = None

    def close(self) -> dict:
        """Explicit `close` for this context: close its BrowserContext, keep browser."""
        had_context = self._context is not None
        self._teardown()
        self._ever_started = False
        self._reopen_armed = False
        return {"ok": True, "closed": had_context, "ctx": self._ctx}

    def shutdown(self) -> None:
        self._teardown()

    def _browser_alive(self) -> bool:
        browser = self._host.browser()
        return browser is not None and browser.is_connected()

    def _ensure_ready(self) -> tuple:
        """Ensure this context has a live BrowserContext + page. Returns (page, error).

        PROCESS WATCHDOG (change browser-headless-panel): a headed browser could be
        killed by the user closing its window; headless has no window at all, so
        the only death this watchdog looks for is the browser process/session dying
        — `browser.is_connected()` (the C++ side additionally checks the worker
        process before it even sends a command). The observable contract is
        unchanged: the death is surfaced ONCE (dead=True) and the next command
        reopens explicitly (AI-explicit reopen), never silently. A context never
        silently creates a BrowserContext that the caller did not ask for: an
        unknown ctx fails in the dispatch loop."""
        if self._browser_alive() and self._context is not None:
            pass
        elif not self._ever_started:
            # First command on a fresh context: this IS the session startup (open).
            err = self._launch_browser()
            if err is not None:
                return None, err
        else:
            # Process/session died since this context opened; watchdog: surface the
            # failure ONCE (never hide a dead session), and let the AI's next
            # command reopen it explicitly.
            if not self._reopen_armed:
                self._reopen_armed = True
                return None, "browser session not connected - issue the command again to reopen"
            self._reopen_armed = False
            err = self._launch_browser()
            if err is not None:
                return None, err
        # Ensure a page exists after a (re)launch or after the active page was
        # closed (headless: there is no user closing tabs, but a page can still be
        # closed by the page itself). Restoring it keeps the "same session across
        # steps" contract.
        if self._page is None or self._page.is_closed():
            try:
                self._page = self._context.new_page()
            except Exception as e:
                return None, f"failed to open a page: {e}"
        return self._page, None

    # -- permission state (observability) --------------------------------------

    def _read_permissions(self, page) -> dict:
        """Read the current origin's permission states (best effort, secure
        context only). Stashed on the session so _emit_record can include it
        WITHOUT leaking it into the model-visible snapshot text."""
        try:
            js = ("async () => { const out = {}; "
                  "try { out.notifications = (await navigator.permissions.query("
                  "{name:'notifications'})).state; } catch(e) {} "
                  "try { out.geolocation = (await navigator.permissions.query("
                  "{name:'geolocation'})).state; } catch(e) {} "
                  "return out; }")
            res = page.evaluate(js)
            return res if isinstance(res, dict) else {}
        except Exception:
            return {}

    # -- snapshot ------------------------------------------------------------

    def _snapshot(self, page) -> dict:
        """Return the model-visible snapshot dict (text only, no counters)."""
        try:
            text = page.inner_text("body", timeout=OP_TIMEOUT_SEC * 1000)
        except Exception:
            # Some pages report no body innerText; fall back to textContent.
            try:
                text = page.evaluate("document.body ? document.body.innerText : ''")
            except Exception:
                text = ""
        truncated = False
        if text is None:
            text = ""
        if len(text) > MAX_SNAPSHOT_CHARS:
            text = text[:MAX_SNAPSHOT_CHARS]
            truncated = True
        # Read permission states here (side effect on session) so the record can
        # observe the auto-denial WITHOUT the states leaking into model content.
        self._last_permissions = self._read_permissions(page)
        denied = sum(1 for v in self._last_permissions.values() if v == "denied")
        self._permission_denied = denied
        return {
            "ok": True,
            "url": page.url,
            "title": page.title(),
            "snapshot": text,
            "snapshot_len": len(text),
            "truncated": truncated,
        }

    # -- command handlers ----------------------------------------------------

    def _handle_open(self, req: dict) -> dict:
        """Explicit open/reopen of THIS context's BrowserContext.

        Reuses the shared browser (never a second chromium.launch); only a dead
        browser triggers a relaunch here, and only because the C++ side asked
        for `open` explicitly after it saw the death."""
        if self._browser_alive() and self._context is not None:
            return {"ok": True, "ctx": self._ctx,
                    "url": self._page.url if self._page else "", "snapshot": "",
                    "already_open": True}
        err = self._launch_browser()
        if err is not None:
            return {"ok": False, "error": err}
        return {"ok": True, "ctx": self._ctx,
                "url": self._page.url if self._page else "", "snapshot": ""}

    def _launch_for_op(self):
        """Ensure the session is live for an op. Returns a Page, or a dict error."""
        page, err = self._ensure_ready()
        if err is not None and page is None:
            return {"ok": False, "error": err, "dead": True, "needs_relaunch": True}
        if page is None:
            return {"ok": False, "error": "browser page not ready"}
        return page

    def _handle_navigate(self, req: dict) -> dict:
        page = self._launch_for_op()
        if isinstance(page, dict):
            return page
        url = req.get("url", "")
        if not url:
            return {"ok": False, "error": "navigate: url is required"}
        try:
            page.goto(url, timeout=OP_TIMEOUT_SEC * 1000, wait_until="load")
        except PWTimeout:
            return {"ok": False, "error": f"navigate: timed out loading {url}"}
        except Exception as e:
            return {"ok": False, "error": f"navigate: {e}"}
        resp = self._snapshot(page)
        return resp

    def _wait_for_page_ready(self, page) -> None:
        """Wait for a followed page to reach a readable state (best-effort)."""
        try:
            page.wait_for_load_state("domcontentloaded", timeout=OP_TIMEOUT_SEC * 1000)
        except Exception:
            pass

    def _click_opens_new_page(self, page, selector: str) -> bool:
        """Does the clicked element declare a new-window target? (design D1)

        BOUNDED AND NON-WAITING ON PURPOSE. This worker never sets Playwright's
        default timeout, so a waiting read (page.get_attribute) would inherit the
        30s default; pre-check 30s + click 30s = 60s, which is exactly the
        sidecar's BROWSER_RESPONSE_TIMEOUT_MS kill limit (a timeout there kills
        the worker), and the test-side 45s read budget would return "worker
        response timeout" first. page.evaluate takes no timeout and does NOT wait
        for the element (a missing selector yields null immediately).

        ANY failure — evaluate error, page gone, unexpected value — is treated as
        "does not open a new page", so the pre-check can never fail the click.
        `_self` / `_top` / `_parent` are in-place targets; `_blank`, `_new` and a
        named window target open (or reuse) another page and get the longer wait.
        """
        try:
            target = page.evaluate(
                "sel => { const el = document.querySelector(sel);"
                " return el ? (el.getAttribute('target') || '') : null; }",
                selector,
            )
        except Exception as e:
            _log(f"click pre-check failed ({e.__class__.__name__}: {e})"
                 " -> treating this click as in-place")
            return False
        if not isinstance(target, str) or not target.strip():
            return False
        return target.strip().lower() not in ("_self", "_top", "_parent")

    def _handle_click(self, req: dict) -> dict:
        page = self._launch_for_op()
        if isinstance(page, dict):
            return page
        selector = req.get("selector", "")
        if not selector:
            return {"ok": False, "error": "click: selector is required"}
        expects_new_page = self._click_opens_new_page(page, selector)
        wait_sec = NEW_TAB_WAIT_SEC if expects_new_page else NEW_PAGE_WAIT_SEC
        _log(f"click pre-check: selector={selector!r} opens_new_page={expects_new_page} "
             f"wait={wait_sec}s")
        # Design 甲 (follow new tab): a click on a target=_blank result / window.open
        # popup opens a NEW page, and we FOLLOW it (make it active, wait for load) so
        # the AI reads the REAL landing page; an in-place click keeps the current
        # page. This replaces the single-tab close (which dropped the landing page).
        #
        # TAKING THE PAGE IS THREE STEPS, and all three are needed:
        #   ① the session's page handler (see _install_page_handler) records every
        #      page the browser opens while a click is in flight. Checking that list
        #      FIRST is an ordering guard: Playwright attaches event listeners when
        #      you ask for them, so IF a page's event were dispatched before
        #      page.click() returned, a waiter attached afterwards would never see
        #      it and would sit out the whole window (and, for a judged new-tab
        #      click, be recorded as "expected but not observed"). Measured locally
        #      (task 2.2): the synchronous target=_blank page event arrives AFTER
        #      click() returns, so this guard is not the common path here — it is
        #      kept because it costs almost nothing and covers the other order.
        #   ② only when that list is empty do we wait, bounded, for a page event —
        #      that is the page which registers AFTER the click returned (the
        #      1.5s/3s cases).
        #   ③ after the wait expires the list is checked once more, so a page that
        #      did register inside the window is never reported as unfulfilled.
        # The wait is counted from AFTER the click returns: the old code wrapped the
        # click in context.expect_page(), whose window started before the click, so
        # a slow click ate the popup budget.
        self._opened_pages.clear()
        self._collect_opened_pages = True
        click_err = None
        new_page = None
        try:
            try:
                page.click(selector, timeout=OP_TIMEOUT_SEC * 1000)
            except PWTimeout as e:
                click_err = {"ok": False, "error": f"click: timed out waiting for {selector}: {e}"}
            except Exception as e:
                click_err = {"ok": False, "error": f"click: {e}"}
            if click_err is None:
                new_page = self._take_opened_page()
                if new_page is None:
                    try:
                        self._context.wait_for_event("page", timeout=wait_sec * 1000)
                    except PWTimeout:
                        # No page event inside the window: either the click navigated
                        # in-place, or the page is still on its way and registers too
                        # late. Not a click failure either way.
                        pass
                    new_page = self._take_opened_page()
        finally:
            self._collect_opened_pages = False
        if click_err is not None:
            return click_err
        if new_page is not None and not new_page.is_closed():
            self._page = new_page
            self._adopted_tabs += 1
            self._wait_for_page_ready(new_page)
            page = new_page
            _log(f"followed new tab (adopted={self._adopted_tabs})")
        elif expects_new_page:
            # The pre-click check judged this click as opening a page and none
            # registered within its bound. NOT a failure (the user may have blocked
            # the popup, or the page cancelled the default action) and never
            # model-visible — it is recorded on the observability channel only, so a
            # later reader can tell "this click waited and found nothing" apart from
            # "this click was never expected to open a page".
            self._expected_new_tab_unfulfilled = True
            _log("expected a new tab but none registered within "
                 f"{wait_sec}s (recorded, not a failure)")
        resp = self._snapshot(page)
        return resp

    def _handle_type(self, req: dict) -> dict:
        page = self._launch_for_op()
        if isinstance(page, dict):
            return page
        selector = req.get("selector", "")
        text = req.get("text", "")
        if not selector:
            return {"ok": False, "error": "type: selector is required"}
        try:
            page.fill(selector, text, timeout=OP_TIMEOUT_SEC * 1000)
        except PWTimeout:
            return {"ok": False, "error": f"type: timed out waiting for {selector}"}
        except Exception as e:
            return {"ok": False, "error": f"type: {e}"}
        resp = self._snapshot(page)
        return resp

    def _handle_snapshot(self, req: dict) -> dict:
        page = self._launch_for_op()
        if isinstance(page, dict):
            return page
        # A standalone snapshot always re-reads the LIVE page (the AI must not act
        # on a stale prior snapshot). User-takeover divergence is REMOVED (change
        # browser-headless-panel): a headless browser has no window, the user never
        # navigates the page, so there is no takeover to detect; AI-driven changes
        # are covered by this live re-read itself.
        return self._snapshot(page)

    def _handle_screenshot(self, req: dict) -> dict:
        """Capture THIS context's active page as an inline base64 JPEG.

        change browser-headless-panel. DELIBERATELY does NOT go through
        `_launch_for_op` / `_ensure_ready`: a screenshot MUST NOT implicitly open
        a browser session (spec "Screenshot of a context with no live browser
        session fails visibly"). No live page for this context -> attributable
        `dead:true` / `no_session` error; the C++ `browser_screenshot` export
        pre-checks the same condition before it ever sends this command, so the
        rule holds on both sides of the pipe.

        The response shape is exactly the model-independent contract
        `{ok,image,mime,width,height,byteLength,url,title}` (web-core-shim delta);
        downscale trouble is reported on the observability record instead of
        leaking an extra key into the response.
        """
        page = self._page
        if (not self._browser_alive() or self._context is None or page is None
                or page.is_closed()):
            return {"ok": False, "dead": True, "needs_relaunch": True,
                    "code": "no_session",
                    "error": (f"screenshot: no live browser session for context "
                              f"{self._ctx!r} - open a browser session with a "
                              "browser tool first (screenshot never opens one)")}

        raw_quality = req.get("quality")
        quality = None
        if raw_quality is not None:
            if (isinstance(raw_quality, bool) or not isinstance(raw_quality, int)
                    or not (1 <= raw_quality <= 100)):
                # 1-100 is the JPEG platform hard limit; a value outside it is a
                # protocol misuse (the Dart side already applied the config range).
                _log(f"screenshot: ignoring out-of-range quality {raw_quality!r}")
            else:
                quality = raw_quality
        raw_width = req.get("maxWidth")
        max_width = None
        if raw_width is not None:
            if (isinstance(raw_width, bool) or not isinstance(raw_width, int)
                    or raw_width < 1):
                _log(f"screenshot: ignoring invalid maxWidth {raw_width!r}")
            else:
                max_width = raw_width

        try:
            shot_kwargs = {"type": "jpeg", "full_page": False,
                           "timeout": OP_TIMEOUT_SEC * 1000}
            if quality is not None:
                shot_kwargs["quality"] = quality
            data = page.screenshot(**shot_kwargs)
        except Exception as e:
            return {"ok": False, "error": f"screenshot: {e}"}

        self._screenshot_downscale_skipped = False
        width = height = 0
        if max_width is not None:
            data, size, skipped = _downscale_jpeg(data, max_width, quality)
            self._screenshot_downscale_skipped = skipped
            if size is not None:
                width, height = size
        if width == 0 or height == 0:
            # No cap configured (or the resize path could not report dimensions):
            # read them from the produced JPEG. Pillow is the supported install's
            # decoder (see _downscale_jpeg); 0 stays honest if it is missing.
            try:
                from io import BytesIO
                from PIL import Image
                with Image.open(BytesIO(data)) as img:
                    width, height = img.width, img.height
            except Exception:
                width = height = 0
        try:
            url = page.url
            title = page.title()
        except Exception:
            url, title = "", ""
        return {
            "ok": True,
            "image": base64.b64encode(data).decode("ascii"),
            "mime": "image/jpeg",
            "width": width,
            "height": height,
            "byteLength": len(data),
            "url": url,
            "title": title,
        }

    def _handle_relaunch(self, req: dict) -> dict:
        err = self._launch_browser()
        if err is not None:
            return {"ok": False, "error": err}
        return {"ok": True, "ctx": self._ctx,
                "url": self._page.url if self._page else "", "snapshot": "",
                "relaunched": True}


def _emit_record(cmd: str, input_obj: dict, result: dict, session: BrowserSession) -> None:
    """Write the machine-readable observability record to stderr (NOT model-visible)."""
    try:
        record = {
            "tool": cmd,
            "ctx": session._ctx if session is not None else "",
            "input": input_obj,
            "ok": result.get("ok", False),
            "status": "ok" if result.get("ok", False) else "error",
            "snapshot_len": result.get("snapshot_len", 0),
            "url": result.get("url", ""),
            "title": result.get("title", ""),
            "raise_count": session._raise_count if session is not None else 0,
            "popup_closed": session._popup_closed if session is not None else 0,
            "browser_opened": session._browser_opened if session is not None else 0,
            "adopted_tabs": session._adopted_tabs if session is not None else 0,
            "download_denied": session._download_denied if session is not None else 0,
            "permission_denied": session._permission_denied if session is not None else 0,
            "permissions": session._last_permissions if session is not None else {},
            "expected_new_tab_unfulfilled": (
                session._expected_new_tab_unfulfilled if session is not None else False),
            "tabs": len(session._context.pages) if session is not None and session._context else 0,
            # Screenshot observation (change browser-headless-panel): size/bytes of
            # the inline image. The base64 payload itself MUST NOT reach this
            # channel (nor the model-visible text snapshot); only these numbers do.
            "byte_length": result.get("byteLength", 0),
            "image_width": result.get("width", 0),
            "image_height": result.get("height", 0),
            "downscale_skipped": (
                session._screenshot_downscale_skipped if session is not None else False),
            "error": result.get("error", ""),
        }
        print(f"browser-record: {json.dumps(record, ensure_ascii=False)}",
              file=sys.stderr, flush=True)
    except Exception:
        pass


def _probe_available() -> dict:
    """One-shot: is Playwright + a usable Edge/Chromium present? Then EXIT."""
    if sync_playwright is None:
        return {"ok": True, "available": False, "error": "playwright not installed"}
    try:
        with sync_playwright() as pw:
            # Retry the channel probe so a transient load-induced slow cold-launch
            # (the 12.2 condition) is ridden out instead of being reported as
            # "no usable Edge/Chromium". A genuine absence still returns fast and
            # stays false across retries.
            ch = None
            for _ in range(PROBE_ATTEMPTS):
                ch = BrowserSession._probe_channel(pw)
                if ch is not None:
                    break
            if ch is None:
                return {"ok": True, "available": False, "error": "no usable Edge/Chromium"}
            return {"ok": True, "available": True, "channel": ch}
    except Exception as e:
        return {"ok": True, "available": False, "error": f"probe failed: {e}"}


def main() -> None:
    # Force UTF-8 byte streams so the JSON pipe is correct regardless of the
    # Windows console/locale encoding (a locale-mangled byte corrupts the pipe).
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")
        except Exception:
            pass

    host = BrowserHost()
    sessions = {}  # ctx -> BrowserSession (each owns ONE BrowserContext)
    while True:
        line = sys.stdin.readline()
        if not line:  # EOF - parent closed our stdin; exit.
            break
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except json.JSONDecodeError as e:
            print(json.dumps({"ok": False, "error": f"invalid JSON: {e}"}), flush=True)
            continue

        cmd = req.get("cmd", "")
        ctx = req.get("ctx") or ""

        # `available` is a one-shot probe: respond, then exit so the parent's
        # one-shot subprocess run sees a clean termination.
        if cmd == "available":
            print(json.dumps(_probe_available(), ensure_ascii=False), flush=True)
            host.shutdown()
            for sess in sessions.values():
                sess.shutdown()
            return

        session = None
        try:
            if cmd == "stats":
                result = {
                    "ok": True,
                    "browser_pid": host.browser_pid(),
                    "browser_contexts": host.context_count(),
                    "contexts": len(sessions),
                    "ctxs": sorted(sessions.keys()),
                }
            elif cmd == "open":
                if not ctx:
                    result = {"ok": False, "error": "open: ctx is required"}
                else:
                    session = sessions.get(ctx)
                    if session is None:
                        session = BrowserSession(host, ctx)
                        sessions[ctx] = session
                    session._expected_new_tab_unfulfilled = False
                    result = session._handle_open(req)
            elif cmd == "close":
                session = sessions.pop(ctx, None)
                if session is None:
                    result = {"ok": False, "dead": True,
                              "error": f"unknown context: {ctx!r} - no BrowserContext to close"}
                else:
                    result = session.close()
            elif cmd in ("navigate", "click", "type", "snapshot", "screenshot",
                         "relaunch"):
                session = sessions.get(ctx)
                if session is None:
                    # Never implicitly create a BrowserContext: an unknown ctx
                    # fails visibly and the caller must send `open` first.
                    result = {"ok": False, "dead": True, "needs_relaunch": True,
                              "error": f"unknown context: {ctx!r} - send open first"}
                else:
                    # The per-call record must describe THIS call only: reset the
                    # "expected a new tab but did not observe one" flag before every
                    # command, so a click that did not wait out its bound cannot leave
                    # the flag true on the records of later calls.
                    session._expected_new_tab_unfulfilled = False
                    if cmd == "relaunch":
                        result = session._handle_relaunch(req)
                    elif cmd == "navigate":
                        result = session._handle_navigate(req)
                    elif cmd == "click":
                        result = session._handle_click(req)
                    elif cmd == "type":
                        result = session._handle_type(req)
                    elif cmd == "screenshot":
                        result = session._handle_screenshot(req)
                    else:
                        result = session._handle_snapshot(req)
            else:
                result = {"ok": False, "error": f"unknown command: {cmd}"}
        except Exception as e:
            traceback.print_exc(file=sys.stderr)
            result = {"ok": False, "error": f"worker error: {e}"}

        _emit_record(cmd, req, result, session)
        print(json.dumps(result, ensure_ascii=False), flush=True)

    for sess in sessions.values():
        sess.shutdown()
    host.shutdown()


if __name__ == "__main__":
    main()
