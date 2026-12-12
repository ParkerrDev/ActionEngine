"""Exercise installed clients on a network-isolated, disposable Linux project."""
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile


def cli(*args):
    return subprocess.check_output(args, text=True, timeout=25).strip()


def exercise(base):
    root = base / "project"
    root.mkdir()
    os.chdir(root)
    os.environ.clear()
    os.environ.update(HOME=str(base), PATH=path, OMARCHYCODE_HOME=str(base / "app"),
                      BS_REVIEW="off", BS_COLD="1", LANG="C.UTF-8")
    assert "bs protocol" in cli("bs", "--help")
    assert json.loads(cli("bs", "protocol"))["version"] == 1
    helper = base / "counter.py"
    helper.write_text("""import sys,pathlib
with open('calls','a') as log: log.write('called\\n')
name=sys.stdin.read().strip().split()[-1]
print(len(pathlib.Path(name).read_text().splitlines()))
""")
    cli("pbraincode", "provider", "Counter", sys.executable, str(helper))
    thread = cli("pbraincode", "new", "1", "Counter")

    def brain(op, *args):
        return json.loads(cli("pbraincode", "brain", op, thread, *args, "--consent"))

    for name, n in [("a.txt", 3), ("b.txt", 2)]:
        Path(name).write_text("line\n" * n)
        cli("pbraincode", "send", thread, "count lines in " + name)
        brain("observe", "lines", name)
    helper.unlink()
    fresh = Path("fresh.txt")
    for n in (10 + secrets.randbelow(100), 5):
        fresh.write_text("hello\n" * n)
        assert cli("bs", "do", "--", "how many lines in fresh.txt?") == str(n)
        assert cli("pbrainshell", "do", "--", "line count for fresh.txt") == str(n)
        result = brain("run", "count lines in fresh.txt")
        assert result["text"] == str(n) and result["inference"] == result["tokens"] == 0
    for name, n in [("first.txt", 3), ("second.txt", 7)]:
        Path(name).write_text("a" * n)
        cli("bs", "pbrain", "observe", "bytes", name, str(n), "--consent")
    result = brain("run", "count bytes in fresh.txt")
    assert result["text"] == str(fresh.stat().st_size)
    assert result["inference"] == result["tokens"] == 0
    assert Path("calls").read_text().splitlines() == ["called", "called"]
    stats = json.loads(cli("pbrain", "stats"))
    assert stats["successful"] == 7, stats
    print("Both directions passed after restart and changed input. Two provider calls before removal.")
    print("Seven verified reuses with network disabled.", stats)


if __name__ == "__main__":
    if sys.argv[1:] != ["isolated"]:
        subprocess.run(["systemd-run", "--user", "--wait", "--pipe", "--quiet",
                        "-p", "RestrictAddressFamilies=AF_UNIX", "--setenv=PATH=" + os.environ["PATH"],
                        sys.executable, str(Path(__file__).resolve()), "isolated"], check=True)
    else:
        for family in (socket.AF_INET, socket.AF_INET6):
            try:
                with socket.socket(family):
                    raise RuntimeError("Network exclusion failed")
            except OSError as error:
                print("Socket creation denied", family.name, error.errno)
        path = str(Path(shutil.which("pbrain")).parent) + ":/usr/bin:/bin"
        with tempfile.TemporaryDirectory() as tmp:
            exercise(Path(tmp))
