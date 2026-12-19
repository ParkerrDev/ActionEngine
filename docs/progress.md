# Verification log

Read [the goal](goal.md) and [protocol](protocol.md) for scope. Commands run
in the owning checkout. CI used Rust 1.99.0 on Linux x86_64 and Rust 1.100.1
on Darwin arm64, with SQLite FTS5. Test roots, host homes and shared databases
were disposable. A passing fixture covers only the behavior named here.
Performance trials use a separate local model endpoint.

## Revisions

- [Shared engine 177492b](https://github.com/ParkerrDev/ActionShellEngine/commit/177492b)
  passed bin/check, 106 tests, release builds and tests/upgrade PREVIOUS_BINARY
  on both machines. Subsequent changes cover tests and evidence. Python 3 is needed by the interrupted-writer test.
  The Linux standalone Cargo package rebuilt the identical executable.
  macOS installed SHA-256 `19df35024515fb740468f555946693b5dedd9d77293a4f42f247e58abab4faae`.
  Linux installed SHA-256 `3062c59edfd1081104691a933ecc43e0c7315b26976b26917845be6b31f1a772`.
- [BooCode 65dcf20](https://github.com/ParkerrDev/BooCode/commit/65dcf20)
  includes the integration at 2dfd3f4. The owner installed application
  source bc2d2fe on both desktops. The final Linux cutover tested this
  build, SHA-256 `523b1e74627ef8a93dafd08ca176a1e8e35518cb1138d3002cd0d6ffab7aefd3`.
  Local CI, Rune checks and paired LAN passed in the host checkout.
  See [client evidence](https://github.com/ParkerrDev/BooCode/blob/65dcf20/docs/progress.md).
- [actionshell 812daf4](https://github.com/ParkerrDev/ActionShell/commit/812daf4)
  installed on Linux with the engine pinned by full revision. SHA-256
  `c99834bbc42d8dcd32463abc29837a8d7912ca5180e2fa87c0873558f1a61e3b`.
  Shell 02022d1 was the baseline, 695015c the first shared release.
  4fffbf0 fixed command precedence, 54ca219 honored recording switches
  and b5ef850 recovered late terminal replies.

See [shell checks](results/shell.md) and [evaluation](evaluation.md) for
the reproduction commands and the scope of each measurement.

## Coordination and ownership

| ID | Status and reproduction | Evidence and next action |
| --- | --- | --- |
| C1 | Checked. Separate owners and v1 JSON lines. Run python3 tests/transfer.py and the host's bin/check-cross APP | Both pass on the installed CLIs. Recheck after changing either protocol. |
| C2 | Checked. Shell 02022d1 cargo test passed 494. evals/accept.sh A4 A5 A7 measured gate p99 0.432 ms and idle 6.3 MiB | The original transfer test failed because installed clients lacked v1. Earlier shell commits and uncommitted work were preserved. |
| C3 | Checked. docs/goal.md and this file live in the private master repo | Keep raw logs out of source control. Refresh rows after new runs. |
| C4 | Checked. Existing repositories renamed in place. Run bin/test-upgrade PREVIOUS_BINARY in actionshell | Twice upgraded disposable data, preserved the old command path, action and session, then restored the previous program. The client also retained aliases and history. |
| P1 | Checked for v1. bin/check and cargo test --test cli | Rust library and stdio CLI, read-only MCP, no inference service needed. The host owns provider dispatch and approval. |
| P2 | Checked within device limits. Shell evals/accept.sh, tests/prompt.rs and tests/shell.rs | Terminal tests passed 24 consecutive runs at b5ef850. Final shell passed all 417 tests. Timing and live-device exclusions are recorded in the shell log. |
| P3 | Host evidence. bin/test, guarded migration, bin/check-lan, bin/check-openair, bin/check-mac | Client owner verified migration, LAN, appearance and accounts. Live Elevate status and audit responded. python3 tests/host_boundary.py confirmed the installed client rejects unsupported modes and forwards cancellation to a disposable broker. No live privileged approval or cancellation was tested. |
| P4 | Checked. Cargo.lock pins a published engine revision. Build archives independently | Engine owns actions, act, slots, plan, learn, memory, craft, soul, guard, health, trace and fuzzy matching. Shell keeps terminal record collection, model picks, review scheduling, GPU and Bend. |

## Learning and integration

| ID | Status and reproduction | Evidence and next action |
| --- | --- | --- |
| L1 | 177492b cargo test --test storage --test transfer --test workflows | Replaced root rejected in a live session, eight concurrent writers, terminated transaction, opt-outs, review, FTS5 search, conflict handling, pinning, archive and undo passed. Forgetting is reversible archival. |
| L2 | cargo test --test composition and cargo test act | Backward-only dependencies, conditional outputs, bounded repeats, previews, checks and stopping on partial dispatch passed. Shell and MCP are trusted local host operations. Imported records cannot dispatch them. |
| L3 | cargo test --test workflows and --test storage | Outcome accounting includes unavailable, rejected, failed, cancelled and unknown outcomes. Typed host usage is optional. No raw transcript, tool output or path in exported actions. |
| L4 | cargo test --test workflows and the shell's C1, C3, C8 | Verified, varying slots in file reductions, totals and literal filters. Bounded sequence mining emits suggestions only. Existing local .act learning and skills remain available. General multi-tool program induction is outside the automatic path. |
| L5 | cargo test --test workflows --test reuse | Incorrect proofs, duplicate input, old implementations and stale undo tested. Execution requires active evidence. Verify quarantines a stale version and undo restores the previous one. |
| L6 | cargo test --test transfer --test workflows | Exact execution, FTS5 with BM25, prefix and lexical ranking and bounded typo fallback. Partial plans bind reviewed skills to current action revisions. Host cost order and available models are separate. No model dispatch. |
| L7 | cargo test optimize, cargo test --test reduction, cargo run --release --example measure and host bin/check-knowledge APP | Counterexample rejected. Native optimization compared with reference on ten edge cases and nine paired trials. Both hosts retained revision 2 for a slower candidate. Shell C4 shortened 7/10 checked actions. Pure reductions discard unused counts, reuse duplicates and fold literals. Parallel won 6/9 on Linux, 9/9 on Mac. The library keeps it opt-in. No shell or MCP effects are reordered. |
| L8 | evals/longitudinal.py and cargo test --test workflows | Deterministic, measured-cost and contextual bandit policies compared only in replay. Corrections, undo and age-based retirement are local. Pins survive cleanup. |
| I1 | actionshellengine --help, actionshellengine protocol, host bin/check-knowledge APP | Stats, actions, skills, memory, learn, optimize, verify, history, explain, inspect, correct and undo tested. Undo only moves a record head. |
| I2 | Shell b301a29 and host tests/brain.py | Host checked help-gated discovery, malformed streams, stale approvals, write denial, cancellation, restart, resume and usage. No retry after dispatch. |
| I3 | c2df03b with client 3399fda, repeated on 177492b with bc2d2fe. bin/check-knowledge APP, --emit, --receive | Paired OpenAir transfer of a six-field definition passed in both directions. No credentials. Both devices rejected altered scope, digest and fields and required two verified local examples. Staged skill review, conflict, preference lookup and retirement passed. |
| I4 | Host bin/check-agents APP --history and --desktop, bin/check-knowledge APP --clients | Client owner exercised multiple panes, denied writes, recovery, PTY and Rune. The shell shows the reused action and inspection command in a terminal. |

## Acceptance

| ID | Status and reproduction | Evidence and next action |
| --- | --- | --- |
| V1 | python3 tests/transfer.py --local and bin/check-cross APP | Server counted two requests using 127 tokens, then zero requests and zero tokens. Removed provider. Linux denied both IPv4 and IPv6 sockets. Nine verified uses after restart on new and changed files. Reverse direction used actual shell wc output. |
| V2 | cargo test --test reuse --test transfer --test workflows --test storage and cargo test optimize | Wrong intent, unauthorized access, other project, missing file, changed file, symlink, correction, stale implementation, failed verification, wrong optimization and interrupted writes exercised. |
| V3 | python3 evals/longitudinal.py | 240 chronological tasks per arm, 144 before holdout. See the evaluation for separate local and offline evidence. No frontier benchmark API configured. |
| V4 | 695015c evals/accept.sh C1 C2 | All ten eligible requests used zero calls by their third use. 1,000 unrelated actions changed none of 15 pick prompts. Both initial agent prompts were 704 tokens. Full live trials verified 443 of 720, with 419 correct reuses and 277 fallback failures. See evaluation.md for explicit costs and tail latency. |
| V5 | bin/check, cargo package --locked, bin/test-upgrade, evals/accept.sh, host bin/test, git ls-remote | B2, B3 and G1 excluded by the owner to leave live devices unchanged. The combined ledger has 47 passes. A8 solved 30/30 with a median 1,818 new tokens per verified success. See the shell log for versions, earlier misses and interrupted attempts. |
