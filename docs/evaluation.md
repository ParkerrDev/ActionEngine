# Learning and replay measurements

Run these checks from the actionshellengine checkout with the three commands on PATH.
Only the two commands with the local flag need inference. They use the
OpenAI-compatible server on 127.0.0.1 port 8082. Keep other requests off
that endpoint. The live and offline trials use only synthetic data.

```sh
python3 tests/host_boundary.py
python3 tests/transfer.py
python3 tests/transfer.py --local
python3 evals/longitudinal.py --trials 3 > offline.jsonl
python3 evals/longitudinal.py --local --trials 3 > local.jsonl
python3 evals/report.py offline.jsonl local.jsonl
```

The transfer test starts in an empty project. A non-shell BooCode
provider solves two requests and the client verifies them from disk.
The driver removes the provider program, denies IPv4 and IPv6 socket
creation using the Linux user service manager and starts a new process
for each request. On two versions of a randomly named file, the shell
handles three phrasings and BooCode runs a fourth. Two real shell
byte counts teach the reverse action. The ninth result is checked against
the current file size. The driver checks the call log and nine successful
engine runs. A missing network sandbox is a test failure.

## What the longer trial measures

The v2 driver in 177492b uses seeds 571, 572 and 573. Each trial runs four
arms in rotating order with separate project state. Each sees 240 events.
The final 96 change phrasing and file contents and introduce a new operation.
The corpus includes missing files, ambiguous requests, denied reads and
empty files. A Python reference checks each answer, including expected
abstentions, and checks file state after every request. No retries or
background inference run in these trials. A correction is an answer that
would need correction. Human edits were not measured.

The first verified ordinary answer enables the fixed experiment notes in
the memory and skills arms. The full arm also sends checked observations
until the project has evidence for the relevant operation. Bad replies
never become demonstrations. The engine can then supply a result directly
from the new file. No remote provider account was configured for this
experiment. There is no price feed for the local hardware. Dollar values
are unknown and remain null.

Elapsed time includes retrieval, inference or utility execution, observation
and explicit learning. It excludes data generation, preparing the input file,
the independent scorer and process startup for the persistent engine.
Latency values are medians of per-trial percentiles. Lookup time includes
reading the project file on an action hit. Memory covers the engine process,
excluding the driver, provider and model. Idle is a process sample just after
opening the database. Peak is its operating system high-water mark.

## Offline utilities

[Three trials at 177492b](results/offline-v2.jsonl) use real wc and grep
processes. The fixture supplies the operation to the utility. No model or
token costs are simulated. This measures tool overhead and bypasses.
It cannot establish whether a model follows instructions.

| Arm | Verified | Calls | Reuses | Median time per 240 tasks | Task median | Task p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Provider | 720/720 | 720 | 0 | 718.0 ms | 2.35 ms | 5.33 ms |
| Memory | 720/720 | 720 | 0 | 1304.4 ms | 3.07 ms | 14.78 ms |
| Memory and skill | 720/720 | 720 | 0 | 1416.3 ms | 3.35 ms | 11.10 ms |
| Full engine | 720/720 | 174 | 546 | 379.6 ms | 0.32 ms | 4.67 ms |

Full-engine runs ranged from 358.0 to 438.7 ms. Explicit learning took
328.3 ms across the three trials. Median lookup took 292 microseconds.
Median idle and peak RSS were 5,252 and 13,760 KiB. All three policies
verified 288/288 holdouts in offline replay. Median holdout times were
91.7 ms for deterministic routing, 73.7 ms for measured cost and 83.3 ms
for contextual Thompson sampling.

An [earlier offline run](results/offline-v1.jsonl) at c2df03b used a
different prompt format and had worse full-engine p95 than the utility
baseline. These short timings are sensitive to system load. Compare arms
within a run and repeat on the target host before changing policy.

## Live protocol and pilot

The server advertised qwen4-35b-a3b-geode-q4i. Sampling temperature was
zero, reasoning was disabled and each answer had an eight-token cap.
The v1 pilot presented file contents as an unnamed JSON string. Only
42/240 baseline outcomes verified. On six manually repeated ordinary
requests the answer was always “ask”. I stopped that pilot, supplied named
files with literal newlines or explicit file status to all four arms, and
restarted the experiment. A separate preflight mixed up the corpus and
protocol versions and stopped at the first RPC. The completed trials below
use corpus v2 and RPC v1. Preflight calls and incomplete experiments are
excluded from the paired comparison.

## Live Qwen results

[Raw measurements](results/local-v2.jsonl) use the 177492b driver with
the installed c2df03b engine held fixed across all arms and all three
trials. The following host update was kept out of the live comparison.
The v2 offline trial and the final cross-client replay used 177492b.
The live results are evidence about the shared learning path in c2df03b.
They do not measure the new directory identity check or the opt-in library
for parallel counts. Other builds were active on the machine during testing.

| Arm | Verified out of 720 | Holdout out of 288 | Corrections needed | Calls | Reuses | Total tokens | Tokens per success |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Model only | 394 | 142 | 326 | 720 | 0 | 58,914 | 149.53 |
| Memory | 147 | 53 | 573 | 720 | 0 | 67,869 | 461.69 |
| Memory and skill | 140 | 71 | 580 | 720 | 0 | 77,028 | 550.20 |
| Full engine | 443 | 204 | 277 | 301 | 419 | 31,854 | 71.91 |

The full engine used 45.9% fewer tokens overall and 51.9% fewer tokens per
verified outcome than the model alone. All 419 reused outputs verified,
including 197 on the chronological holdout. No wrong action executions
occurred. Of 301 fallback calls, only 24 returned an acceptable answer.
The 277 errors group incorrect answers and responses outside the
required short format together. These results apply to the synthetic counting tasks
and abstentions. They cannot predict general coding accuracy.

| Arm | Verified per trial | Median elapsed per 240 | Elapsed range | Task median | Task p95 | Median lookup | Total learning |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Model only | 129 to 133 | 108.2 s | 107.9 to 149.1 s | 416 ms | 652 ms | n/a | 0 ms |
| Memory | 45 to 53 | 135.7 s | 118.0 to 159.1 s | 570 ms | 706 ms | 614 µs | 179 ms |
| Memory and skill | 41 to 56 | 150.2 s | 146.6 to 174.3 s | 616 ms | 787 ms | 922 µs | 281 ms |
| Full engine | 141 to 157 | 63.0 s | 60.2 to 75.3 s | 2.26 ms | 857 ms | 576 µs | 398 ms |

The engine's median idle and peak RSS were 5,352 and 13,796 KiB in the
full arm. Maximum provider prompt size was 239 bytes alone, 275 with
memory, 337 with both notes and 334 on the full arm's remaining calls.
Only the selection prompts with 1,000 unrelated actions stayed unchanged
in the separate shell test.

The memory and skill arms lost accuracy. They added instructions to a
short-answer prompt with a tight token cap. This experiment does not
isolate whether the extra text, its placement or model behavior accounts
for the change. The higher full-arm p95 occurs in the slow fallback part
of the distribution. At least 133 direct reuses completed in each trial,
so those hits also explain the very low median. Keep notes on demand and
evaluate prompt format and output budget separately before enabling
automatic injection.

For the 288 chronological holdouts, deterministic routing verified 204
outcomes. The adaptive policy verified 178 and the bandit verified 183.
Their median times per 96 events were 22.0, 33.9 and 22.4 seconds.
Replay selects a recorded result and elapsed time for each input. It does
not simulate the state that a different sequence of earlier selections
might have produced. No adaptive routing policy was promoted.

## Installed cutover

With actionshellengine 177492b and actionshell 812daf4, the installed clients trained
using a real non-shell provider. Strata's global counters increased by
two requests, 123 prompt tokens and four output tokens. After provider
removal they increased by zero requests, zero prompt tokens and zero
output tokens over nine verified reuses. A previously unseen file had 22
lines, then five after rewriting it. The reverse test returned 30 bytes.
A second run began at 68 lines and again recorded zero requests and zero tokens during all nine reuses. Each run picks a new filename and initial length. The engine's
usage counters are optional, so the proof uses provider and server counters
plus network denial. The server must be idle for the global counter check.

In the separate paired OpenAir test, each host exported the same six-field
action definition. Each receiver staged it, refused early execution, then
verified two local examples and replayed a four-line file with no inference.
The paired transport carries no project transcript or provider account.
