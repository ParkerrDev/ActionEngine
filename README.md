# Action Shell Engine

Teach a program by showing it examples of the input and output you want.

[Try the line-counting example](#try-it-in-a-new-directory)

<details>
<summary><a name="install"></a><b>Install</b></summary>

Use Rust 1.99, Python 3 for tests, pkg-config and SQLite with FTS5.
On macOS use Homebrew SQLite if the system library lacks FTS5.

```sh
bin/check
bin/install
actionshellengine protocol
```

The binary lives in `~/.local/bin` or `$XDG_BIN_HOME`. Run `bin/install rollback`
to restore the previous binary. No model, account, daemon or GPU is needed.
The shell embeds the same library. BooCode discovers the installed CLI.

</details>

<details>
<summary><a name="try-it-in-a-new-directory"></a><b>Try it in a new directory</b></summary>

```sh
printf 'oak\nash\n' > a.txt
printf 'lime\n' > b.txt
printf 'ash\noak\nlime\n' > c.txt
actionshellengine observe lines a.txt 2 --consent
actionshellengine observe lines b.txt 1 --consent
actionshellengine explain 'how many lines in c.txt?'
actionshellengine run 'how many lines in c.txt?' --consent
actionshellengine history
```

The first observation creates a candidate. The second distinct input
activates it after a separate count agrees. If you also have ActionShell,
`bs do -- 'count lines in c.txt'` uses the same action. Explicit shell paths
still select a program. An unrecognized request to the standalone CLI fails
without calling a model.

Inspect a revision with `actionshellengine inspect ID`. Run `actionshellengine optimize ID --consent`
to compare native and reference implementations. Timing can be inconclusive.
To stop selection use `actionshellengine correct ID --consent`. Use the returned revision
with `actionshellengine undo ID --consent` to restore the earlier definition. Undo only
moves the project record. It cannot reverse an external change.

</details>

<details>
<summary><a name="keep-project-knowledge"></a><b>Keep project knowledge</b></summary>

```sh
printf 'Run the release checks before tagging.\n' | actionshellengine learn skill release --consent
actionshellengine skills release
actionshellengine learn soul local --consent < SOUL.md
actionshellengine memory
actionshellengine mine
```

Markdown is read from stdin, up to 8 KiB. Refine a note with its current
revision after the name. A conflicting edit fails. Review applies to a
specific revision. `forget` archives a record and removes it from discovery.
Its revision history stays available for undo. This is not secure erasure.

Records live under `$ACTIONSHELLENGINE_HOME` or the XDG data directory in `actionshellengine/state.db`.
Each canonical project directory has a separate scope. Off, no, false and
0 disable the corresponding ACTIONSHELLENGINE_LEARN or ACTIONSHELLENGINE_RECORD control. The
shell's BS_LEARN and BS_RECORD switches also apply. Sharing is explicit.
Never include account data or secrets in notes. The content filter is a
backstop and cannot recognize every sensitive fact.

Read the [protocol](docs/protocol.md) for integration and the
[verification log](docs/progress.md) for tested scope and open checks.

</details>
