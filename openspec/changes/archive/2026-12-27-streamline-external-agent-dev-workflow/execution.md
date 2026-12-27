# Execution Record: `streamline-external-agent-dev-workflow` (Stage F3)

## Automated Engineering Verification
- **Rust 6-Crate Workspace Tests (`cargo test --locked --workspace --manifest-path rust/Cargo.toml`)**:
  - `aliasagent-core`: **471 passed, 0 failed** (including `native::chat::independent::tests::explicit_receipt_delivery_respects_can_read_and_preserves_replay_and_text_free_events`)
  - `aliasagent` CLI: **13 passed, 0 failed** (including `dev_group_parsing_composition_and_defaults`, `mcp_server_handshake_and_participant_only_filtering`, and both `route_contract` tests)
  - `task_cli`: **1 passed, 0 failed**; Audio/music 5 crates: **14 passed, 0 failed**
  - Total: **499 passed, 0 failed, 0 warnings**.
- **Dev Binaries Built (`cargo build --locked --bins --manifest-path rust/core-host/Cargo.toml --target-dir rust/core-host/target`)**: `aliasagent-core.exe` & `aliasagent.exe` built cleanly (0 warnings).
- **MCP Stdio Verification**:
  - `aliasagent --profile dev mcp-server`: `initialize` returned `protocolVersion: "2024-11-05"`, `tools/list` returned **9 canonical tools**.
  - `aliasagent --profile dev mcp-server --participant-only`: `initialize` passed (including Windows UTF-8 BOM stripping), `tools/list` returned strictly **6 `aliasagent_participant_*` tools**, and live `tools/call aliasagent_participant_whoami` returned the bound caller `Antigravity·F3验收` and its authorized groups (`isError: false`).

## Real Dev Dogfooding Acceptance (Unique Dev Build, `%USERPROFILE%\.aliasagent-dev`, Port `16706`)
- **Registered External Caller**: `Antigravity·F3验收` (`callerId = dcac17d0-fa47-4d83-bae8-346b767cbf23`).
- **Initial Dogfooding Findings Caught & Fixed**:
  1. `dev-group open` initially read `created["members"]` (`null`) instead of `created["group"]["members"]` on group `806c95e7-45bb-48b8-9274-8e8c65726af6` (preserved honestly in dev DB without deleting) → fixed in `dev_group.rs::run_open` and verified returning all 3 members.
  2. `mcp_server.rs` line reader hit `-32700` when Windows PowerShell piped a leading UTF-8 BOM `\u{feff}` on line 1 → fixed with `.trim_start_matches('\u{feff}')` and verified `initialize` exits `0` cleanly.
- **Full End-to-End Dogfooding Run**:
  - `dev-group open`: created `阶段F3·外部Agent狗粮开发验收` (`groupId = 369cd25b-e399-430f-8793-0cf4d6711ff9`, `ownerMemberId = 280fbb0a-3d24-4531-8ca7-c11b2b83d871`, 3 members `开发群主` / `开发编码员` / `代码审查员`, granted `Antigravity·F3验收` `participantId = bdcb59df-eea8-4f9b-9838-8687220171f4` with `read`/`send`/`delegate`).
  - `dev-group delegate-wait` (`DELEGATE_WAIT_EXIT=0`, `requestId = 3b011217-eb44-426d-9b0c-11bf9248a36c`, `clientSendId = 5bc9df59-ab60-47d2-ad61-941f4ed2c3ca`):
    - Posted requirement under real external author `Antigravity·F3验收` (`GROUP_VIEW_HAS_EXT_AUTHOR=True`).
    - Owner published formal work `W44014a99-56c2-4cbf-87e2-62cd57e22c85`; coder claimed work (with F2 `unlockedTools`), ran `read_file` on `rust/core-host/src/bin/aliasagent/dev_group.rs` L1–15 confirming `DEFAULT_WAIT_TIMEOUT_MS = 60_000`, executed `run_command(Write-Output 'F3-DOGFOOD-OK')`, and reported (`seq=3709`); reviewer independently verified via `read_file` (`seq=3712`); owner completed work (`state = done`, `seq=3715`).
    - Explicit `participant receipt` returned `delivery = {"publicSeqs":[3700,3702,3705,3709,3710,3712,3715],"works":[{"id":"W44014a99-56c2-4cbf-87e2-62cd57e22c85","state":"done","title":"..."}]}` with 7 public messages and zero private tool bodies.
  - `dev-group summary --group 369cd25b-e399-430f-8793-0cf4d6711ff9 --request-id 3b011217-eb44-426d-9b0c-11bf9248a36c`: resolved `requestId -> clientSendId`, returned `status = completed`, formal work `W44014a99` (`done`), and all 7 public messages.
- **Non-Interactive Read-Only GUI Screenshot**: `build/history-review/stage-f3-dev-accept.png` (`ALERTS=0`, graceful `core.shutdown --empty` exit 0, port `16706` released, zero dev chats deleted). Visually verified `外部参与者 (1): Antigravity·F3验收 · 应用外`, `委托 · 已完成`, coder/reviewer/owner collaboration replies, and zero alerts.
- **Independent Post-Review (`caa7b7de`)**: **`VERDICT: PASS`** (0 blockers).
