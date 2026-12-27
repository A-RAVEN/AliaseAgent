## ADDED Requirements

### Requirement: Deadlock-free worker teardown and scoped handle inheritance
`browser.cpp::stop_worker()` SHALL terminate the browser worker and its descendant process tree before joining `g_stderr_thread`. `start_worker()` SHALL restrict inherited handles on Windows via `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` to only the worker's stdio pipes, and `shutdown_worker_atexit()` and `browser_available()` probe state SHALL be thread-safe.

#### Scenario: Stopping a hung browser worker does not deadlock
- **WHEN** the browser worker process hangs and fails to close stderr upon stdin EOF and `stop_worker()` is invoked
- **THEN** the worker and its descendant processes are terminated before `g_stderr_thread.join()` is called, so teardown completes promptly without deadlocking.
