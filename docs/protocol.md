# Local protocol v1

Run in the project root. Check `actionshellengine protocol` and require version 1 and
the desired capability. Send one JSON object per line to `actionshellengine rpc`.
The client supplies a request ID. A result has `version`, `id`, `type` set
to `result` and a `data` object. An error has `type` set to `error` and
a `message`. Limit input to one MiB per frame. Malformed JSON does not
advance a revision. Interrupting the process rolls back open transactions.
Check history before resubmitting after a lost acknowledgement.

```json
{"version":1,"id":"1","op":"observe","source":"example","text":"count lines in a.txt","steps":[{"op":"lines","path":"a.txt"}],"answer":"2","consent":true}
{"version":1,"id":"2","op":"observe","source":"example","text":"count lines in b.txt","steps":[{"op":"lines","path":"b.txt"}],"answer":"1","consent":true}
{"version":1,"id":"3","op":"explain","text":"how many lines in c.txt?"}
{"version":1,"id":"4","op":"run","text":"how many lines in c.txt?","consent":true}
```

The host authenticates the caller, checks the project and obtains consent
before passing a grant. A boolean on a local pipe is an assertion from a
trusted host. It is never stored as a capability. An imported definition
cannot confer privileges. The only automatic shared operations are bounded
reads of regular, non-hidden project text files. No symlinks, absolute paths,
parent paths, binary content, more than 64 components or files over 8 MiB.

| Operation | Fields | Behavior |
| --- | --- | --- |
| observe | source, text, steps, answer, consent | Independently check the request, typed trace and result. Store operation shape and argument digests. |
| explain, run | text, consent for run | Preview reads, support, strategy and fallback. Run returns fresh text and numeric inference and token counts. |
| suggest | text, optional small_model and agent | Suggest one verified action, reviewed skill or host fallback. No provider dispatch. |
| mine | none | Return repeated adjacent action sequences for review, bounded to 1,024 events and four steps. |
| actions, history, stats | none | List current procedures, revisions or aggregate outcomes. |
| learn | kind, name, content, consent | Create Markdown. Editing requires revision. Optional ttl in seconds, pinned flag and dependency on an active action revision. |
| skills, memory | optional text | Search current reviewed records. At most eight results. |
| inspect | revision | Show the current record including staged content for local review. |
| optimize | revision, consent | For a verified reduction, check ten edge cases and nine paired trials. Promote with seven wins and over ten percent lower median time. |
| feedback | outcome, consent | Count failure, cancelled or unknown. Feedback cannot authorize a success. |
| archive | days, consent | Archive up to 32 unpinned procedures and notes idle longer than the supplied number of days. Return individual undo revisions. |
| correct, forget, undo | revision, consent | Deprecate, archive or restore the previous head. Require a current revision. |
| export | name, revision, channel, consent | Return one eligible definition under bundle. |
| import | bundle, channel, consent | Verify shape and digest, stage locally. Identical content is idempotent. Conflicts leave the existing revision unchanged. |
| verify | revision, consent | Confirm human review of staged Markdown. Actions still need two local observations. |

Examples of two-slot procedures follow. Both positions must vary among
verified demonstrations. The syntax is finite. The engine does not infer
an arbitrary program from a transcript.

```json
{"version":1,"id":"5","op":"observe","source":"example","text":"total lines in a.txt and b.txt","steps":[{"op":"lines","path":"a.txt"},{"op":"lines","path":"b.txt"}],"answer":"3","consent":true}
{"version":1,"id":"6","op":"observe","source":"example","text":"count lines containing ash in a.txt","steps":[{"op":"lines","path":"a.txt"}],"filter":"ash","answer":"1","consent":true}
```

## Transfer

Export only a current basic count, skill, preference or fact. Project,
environment, failure, correction, SOUL, expiring and dependent notes stay
local. A bundle has exactly version, channel, name, kind, content and digest.
The digest is BLAKE3 over a compact JSON array of the first five values in
that order. Authenticate transport separately. Never trust a digest as proof
of sender identity. Channels are explicit ASCII identifiers of up to 96 bytes.
The receiving project supplies its own channel, consent and independent
evidence. Inspect a staged note before verifying it. No file names, examples,
tokens, account configuration or conversation history are added to bundles.

## Other boundaries

`actionshellengine mcp` offers read-only discovery. Start it only with a host that may
read the selected project's knowledge. The shell's local .act language
can invoke shell and MCP tools. Those trusted local records cannot be
exported through this protocol. A host using the Rust Batch interface
must validate action bindings against its own trusted catalog, implement
availability and policy checks, return verified receipts, handle cancellation
and inspect partial effects. Batch does not grant execution rights.

For the shell, first look for literal `bs protocol` and `bs rpc` in
`bs --help`. Older installations interpret unknown commands as model tasks.
Never retry a turn through a second provider after dispatch.

The optional usage field on observations and feedback contains numeric
input_tokens, output_tokens and latency_ms, with optional cost_micros.
Missing prices stay null. Totals are grouped by project. The engine never
exports host usage. A stale implementation cannot run. Verify will quarantine
a stale record. Undo the quarantine and the invalid revision to return to
the previous definition, checking history at each step.

## Host decisions

A long-lived client should reopen its RPC session after replacing a project
directory or remounting a volume. Every request checks the directory identity.
File reads stay relative to the handle opened when the session started.

The optional model_order array on suggest lists small_model and agent in
host preference order. An empty array requests no model advice. The host can
use its own latency, price and context estimates. Each named provider still
requires its matching availability flag. Neither field grants permission.
A single reviewed skill bound to a current verified action can return
partial_plan with both revision IDs. Inspect the skill, resolve the missing
arguments and preview a separate, explicitly authorized request. Correcting
or retiring the action removes this suggestion.

The Rust reduction module takes a bounded list of counts and sums over
immutable text snapshots already supplied by the host. It validates every
node before pruning unused results, combines duplicate counts, folds fixed
literals, and can count independent snapshots on two threads. It never
schedules shell commands or tool calls. No automatic promotion follows a
library call. Use the independent reference and paired measurements in
`cargo run --release --example measure` to check a proposed schedule.
