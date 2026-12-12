# Verification log

Linux x86_64 and Darwin arm64, Rust 1.99.0, SQLite with FTS5. All commands run
from the owning checkout. Test projects use private temporary directories.
The installed clients are separate programs. A passing fixture covers only
the behaviors described in its row.

| ID | State | Revision and reproducible evidence | Remaining work |
| --- | --- | --- | --- |
| C1 | ongoing | Agreed on separate owners and JSON lines v1. Shell 695015c, engine 031c9df, pBrainCode ed63f70 passed tests/transfer.py | Reconcile final commits |
| C2 | checked | Shell 02022d1, cargo test passed 494. evals/accept.sh A4 A5 A7 measured gate p99 0.432 ms and idle shell 6.3 MiB. Pre-extraction bs lacked protocol discovery | Compare final release |
| C3 | ongoing | Portable goal in docs/goal.md. This log tracks the original IDs | Refresh after each cutover |
| C4 | checked | In-place repository rename. Shell 695015c, bin/test-upgrade PREVIOUS_BINARY twice preserved the command names, session and action, then restored the old executable. evals/checks/I4.sh matched master | Repeat with final binary |
| P1 | partial | 031c9df bin/check, 89 tests on both platforms. pbrain protocol, rpc and read-only mcp | Extend typed procedures and policy |
| P2 | partial | 695015c cargo test passed 410. A1 to A7 except A2 and A6 passed. A2 picked none, A6 missed two replies. A7 measured idle 5.6 MiB | Investigate both failures |
| P3 | external | pBrainCode owner handles rename, migration, provider policies, Elevate, panes and sync. See its docs/progress.md | Reconcile final checks |
| P4 | partial | 695015c uses published pbrain 42c587f for actions, act, slots, plan, learn, memory, craft, soul, guard, health, trace and fuzzy matching. Shell keeps record, pick and review as provider and terminal adapters | Update pin and test clean builds |
| L1 | partial | 031c9df cargo test --test transfer covers versioned Markdown, FTS5 search, scope, review, retirement, undo and transfer | Test interrupted and concurrent writers |
| L2 | partial | 42c587f cargo test actions and cargo test act cover the original .act runtime, checks, shell and MCP parameters | Extend bounded composition |
| L3 | partial | Project observations retain operation and digests. No raw task or file contents in transferred procedures | Include failed runs and timing |
| L4 | partial | cargo test --test reuse checks distinct typed examples. Shell C1 and C3 verified 10/10 learned and 10/10 repaired on next use | Extend beyond single reductions |
| L5 | partial | Candidate, active, staged, deprecated and archived records. cargo test --test reuse rejects wrong results and stale undo | Check regressions and optimization |
| L6 | partial | cargo test --test transfer covers prefix, typo and indexed lookup. Only exact typed actions execute | Compare routing policies |
| L7 | partial | Shell 695015c evals/checks/C4.sh shortened 7 of 10 checked actions without a model | Require measured improvements in shared path |
| L8 | open | Explicit corrections block selection until reverted | Replay policy comparison and consolidation |
| I1 | partial | 031c9df pbrain --help and pbrain protocol list available operations | Add optimize and expand explanations |
| I2 | partial | b301a29 bs --help and bs protocol expose versioned discovery. Host owner reports cancellation, denial, restart and session tests | Recheck final client |
| I3 | partial | 031c9df native arm64 and x86_64 installations. tests/transfer.rs covers channel, digest, conflict and local evidence | Verify live transport |
| I4 | partial | 695015c terminal prints action and zero tokens. Host owner tests terminal and graphical clients | Include review and undo |
| V1 | checked | Initially failed on missing capabilities. python3 tests/transfer.py now verifies seven fresh results with Linux IPv4 and IPv6 sockets blocked after two deterministic provider calls. Provider removed before reuse. Opposite direction checks file byte length | Rerun final release |
| V2 | partial | cargo test --test reuse and --test transfer cover denied, unrelated, ambiguous, symlink, changed request, bad digest and incorrect proof | Add optimization and interruption tests |
| V3 | open | Live local shell tests and deterministic cross-client fixture are separate | Chronological matched trials |
| V4 | partial | 695015c C1 zero calls on all ten third uses. C2 zero prompt growth with 1,000 unrelated actions and no changes in 15 pick prompts | Report costs and variability |
| V5 | ongoing | 031c9df and 695015c pushed to master after local checks. Live B2, B3 and G1 excluded by owner to keep devices unchanged | Complete independent checks and reconcile remote heads |
