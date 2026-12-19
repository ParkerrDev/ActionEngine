# actionshell acceptance log

Use the shell checkout on the target Linux machine. The initial pass
started on 2026-12-11 with the extraction release installed. The source
tree and installed program advanced during this long run. The follow-up
commands below identify the final tested subsets. The shell stores each
latest result in the XDG cache under actionshell-eval/accept/results.tsv.

```sh
evals/accept.sh A1 A2 A3 A4 A5 A6 A7 B1 B4 C1 C2 C3 C4 C5 C6 C7 C8 \
  D1 D2 D3 D4 D5 D6 D7 D8 D9 D10 D11 D12 D13 E1 E2 E3 E4 E5 F1 F2 F3 \
  H1 H2 H3 H4 I1 I2 I3 A8
```

## Initial pass

41 checks passed and five failed. I4 checks the published revision and was
deferred until after publication. The owner excluded B2, B3 and G1 to
avoid changing live devices, installing applications and stopping other
GPU workloads. The GPU guard service check only establishes that it is
enabled and running. It does not establish exclusive GPU access.

| Checks | Result | Observed behavior |
| --- | --- | --- |
| A1, A3 | Pass | No requests for a command, calculation or learned action. Fixed opening overhead was 252 tokens. |
| A2 | Fail | No successful one-token selection in 15 attempts. A later change reserved the visible output for a digit. |
| A4, A5, A7 | Pass | Gate p99 0.361 ms. All 80 math cases correct. Shell idle 5.6 MiB. |
| A6 | Fail | Two unanswered autocomplete requests. |
| A8 | Fail | 10, 10 and 9 verified tasks out of 10. An edit claimed success without a change. |
| B1, B4 | Pass | 35 direct and 11 paraphrased requests matched. 29 of 30 broken commands repaired or explained. |
| C1, C2 | Pass | Ten eligible actions used no model by the third request. Adding 1,000 unrelated actions changed zero of 15 selection prompts. Both agent openings measured 704 tokens. |
| C3, C4 | Pass | Ten repairs kept. Seven of ten actions shortened under the same checks. |
| C5, C6, C7, C8 | Pass | Ranker selected 65.3% after one character, compared to 64.0% by hand. Repeated safe sequence learned. Six action maintenance tasks passed. |
| D1 to D5 | Pass | Local and HTTP MCP, restarted server, on-demand skills, resumed session and automatic compaction. |
| D6 to D13 | Pass | Undo, rewind, revert, goal, loop, schedule, compact and clear. |
| E1, E3, E4, E5 | Pass | Microphone service, no false activation in 10 minutes 30 seconds, CPU recognizer and speech synthesis. |
| E2 | Fail | Median delay 379 ms against a limit below 300 ms. An additional run during inference took 1,006 ms. |
| F1 to F3 | Pass | Six reference lookups, three book lookups and two bounded prompt checks. |
| H1 to H4 | Pass | Bend and Lean proofs, Rust lints and cross-implementation results. |
| I1, I3 | Pass | 410 tests, both builds and the dated evidence table. |
| I2 | Fail | A newer checkout had not yet been installed. |

## Follow-up checks

The shell at b5ef850 recovered an authenticated late Readline response
only while the same input was current. The test ran 24 times with 16 PTY
tests per run. Regression tests also exercise the original keyboard
timeout, delayed redraws, resize and intervening input. Under concurrent
model inference and local builds, A4, A6 and A7 missed their limits in a
follow-up. Gate p99 was 1.090 ms, one completion timed out and terminal
startup added 6.5 ms. These overloaded results remain relevant for a
machine running multiple builds.

The shell at 812daf4 pins actionshellengine 177492b by full Git revision. Two upgrades
and rollback in a disposable home preserved the existing session, action
and executable name. The checksum-verified Linux archive installed without
a source checkout. Its executable matched the installed release byte for
byte. The LLVM count command was on PATH for both literal and paraphrased
held-out tests.

```sh
bin/test-upgrade /path/to/previous/actionshell
bin/package
evals/accept.sh H1 H2 H3 H4 I1 I2 I3 I4
evals/accept.sh A4 A5 A6 A7 E2 A2 A8
```

On 2026-12-12 all eight H and I checks passed at 812daf4. Seven Bend laws
and seven Lean theorems passed. All 42 shared math fixtures and 12 action
records matched. Formatting, strict Clippy, all 417 tests, release builds,
service discovery, documentation and the remote master check passed.

In a follow-up with the model idle, A4 measured 0.371 ms p99 and A5
passed all 80 cases. A6 measured 0.612 ms in replay and 0.349 ms over the
socket at p99 on 63,668 commands. All 1,998 requests received an answer.
A7 measured 6.0 MiB idle, 0.2 ms extra per command and 1.6 ms extra per
terminal startup over 100 starts.

The E2 dry listener measured 273 ms median and 616 ms worst delay with
the model idle. Of 58 recordings, 49 matched the expected action and
arguments, eight produced no action, and one address was transcribed
incorrectly. The test checks start time and coverage, so a pass does
not imply perfect recognition. A2 dispatched 15 of 20 selection prompts,
made two choices and made no incorrect pick. The largest pick used
97 input tokens and one output token.

A8 first completed two 10/10 trials before the terminal session stopped
in trial three. The entire comparison restarted in a transient user unit.
The restarted run completed all three trials, with the following results.
The other harnesses use their most recent three complete runs on this
server in the same 24-hour period, as the existing acceptance script
specifies. The [task measurements](coding.tsv) contain no prompts or
transcripts. The metric is the sum of new prefill and output tokens across
all attempts divided by verified successes. Cached prefix tokens are
reported separately.

| Harness | Tasks solved per trial | Median tokens per success |
| --- | --- | ---: |
| actionshell | 10, 10, 10 | 1,818 |
| Pi | 10, 9, 10 | 3,149 |
| minion | 10, 10, 10 | 4,083 |
| hax | 10, 10, 10 | 6,583 |

The three shell runs measured 1,818, 2,494 and 1,732 tokens per success.
The final result ledger has 47 passing checks from the initial run and
the follow-ups, with B2, B3 and G1 deliberately excluded. This is a
combined ledger across revisions. It does not represent one uninterrupted
50-check run.
