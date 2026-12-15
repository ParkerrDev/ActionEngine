# pbrain

Show pbrain a two-line file and a one-line file. After it verifies both examples, ask how many lines are in a third file. It reads that file and returns `3`.

![Local CLI replay showing two verified observations and a count of three for c.txt](docs/demo.webp)

[Run this example](#try-it-in-a-new-directory) to see the procedure move from candidate to active.

## Install

Use Rust 1.99, Python 3 for tests, pkg-config and SQLite with FTS5.
On macOS use Homebrew SQLite if the system library lacks FTS5.

```sh
bin/check
bin/install
pbrain protocol
```

The binary lives in `~/.local/bin` or `$XDG_BIN_HOME`. Run `bin/install rollback`
to restore the previous binary. No model, account, daemon or GPU is needed.
The shell embeds the same library. pBrainCode discovers the installed CLI.

## Try it in a new directory

```sh
printf 'oak\nash\n' > a.txt
printf 'lime\n' > b.txt
printf 'ash\noak\nlime\n' > c.txt
pbrain observe lines a.txt 2 --consent
pbrain observe lines b.txt 1 --consent
pbrain explain 'how many lines in c.txt?'
pbrain run 'how many lines in c.txt?' --consent
pbrain history
```

The first observation creates a candidate. The second distinct input
activates it after a separate count agrees. If you also have pbrainshell,
`bs do -- 'count lines in c.txt'` uses the same action. Explicit shell paths
still select a program. An unrecognized request to the standalone CLI fails
without calling a model.

Inspect a revision with `pbrain inspect ID`. Run `pbrain optimize ID --consent`
to compare native and reference implementations. Timing can be inconclusive.
To stop selection use `pbrain correct ID --consent`. Use the returned revision
with `pbrain undo ID --consent` to restore the earlier definition. Undo only
moves the project record. It cannot reverse an external change.

## Keep project knowledge

```sh
printf 'Run the release checks before tagging.\n' | pbrain learn skill release --consent
pbrain skills release
pbrain learn soul local --consent < SOUL.md
pbrain memory
pbrain mine
```

Markdown is read from stdin, up to 8 KiB. Refine a note with its current
revision after the name. A conflicting edit fails. Review applies to a
specific revision. `forget` archives a record and removes it from discovery.
Its revision history stays available for undo. This is not secure erasure.

Records live under `$PBRAIN_HOME` or the XDG data directory in `pbrain/state.db`.
Each canonical project directory has a separate scope. Off, no, false and
0 disable the corresponding PBRAIN_LEARN or PBRAIN_RECORD control. The
shell's BS_LEARN and BS_RECORD switches also apply. Sharing is explicit.
Never include account data or secrets in notes. The content filter is a
backstop and cannot recognize every sensitive fact.

Read the [protocol](docs/protocol.md) for integration and the
[verification log](docs/progress.md) for tested scope and open checks.
