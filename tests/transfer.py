"""Exercise installed clients and replay with IPv4 and IPv6 disabled on Linux."""
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
from urllib.request import urlopen

SCRIPT = str(Path(__file__).resolve())
PATH = str(Path(shutil.which("actionshellengine")).parent) + ":/usr/bin:/bin"
HELPER = r'''import sys, pathlib, json
from urllib.request import Request, urlopen
prompt = sys.stdin.read().strip()
name = prompt.split()[-1]
assert name in ("a.txt", "b.txt")
data = pathlib.Path(name).read_text()
with open("calls","a") as log:
    log.write("called\n")
if sys.argv[1] == "fixture":
    print(len(data.splitlines()))
else:
    url = "http://127.0.0.1:8082/v1/"
    with urlopen(url + "models", timeout=5) as reply:
        model = json.load(reply)["data"][0]["id"]
    task = prompt + ". Give just the decimal number. File contents follow.\n" + data
    body = dict(model=model, messages=[dict(role="user", content=task)], temperature=0,
                stream=False, reasoning_effort="none", max_tokens=8)
    req = Request(url + "chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urlopen(req, timeout=30) as reply:
        response = json.load(reply)
    with open("usage", "a") as log:
        log.write(str(response["usage"]["total_tokens"]) + "\n")
    print(response["choices"][0]["message"]["content"].strip())
'''


def cli(*args):
    return subprocess.check_output(args, text=True, timeout=50).strip()


def isolated(*args):
    subprocess.run(["systemd-run", "--user", "--wait", "--pipe", "--quiet",
                    "-p", "RestrictAddressFamilies=AF_UNIX", "--setenv=PATH=" + PATH,
                    sys.executable, SCRIPT, "isolated", *args], check=True)


def prepare(base):
    os.chdir(base / "project")
    os.environ.clear()
    os.environ.update(HOME=str(base), PATH=PATH, OMARCHYCODE_HOME=str(base / "app"),
                      BS_REVIEW="off", BS_COLD="1", LANG="C.UTF-8")


def brain(thread, op, *args):
    return json.loads(cli("boocode", "brain", op, thread, *args, "--consent"))


def train(base, mode):
    (base / "project").mkdir()
    prepare(base)
    assert "bs protocol" in cli("bs", "--help")
    assert json.loads(cli("bs", "protocol"))["version"] == 1
    helper = base / "counter.py"
    helper.write_text(HELPER)
    cli("boocode", "provider", "Counter", sys.executable, str(helper), mode)
    thread = cli("boocode", "new", "1", "Counter")
    for name, n in [("a.txt", 3), ("b.txt", 2)]:
        Path(name).write_text("".join(f"row {i}\n" for i in range(n)))
        cli("boocode", "send", thread, "count lines in " + name)
        assert brain(thread, "observe", "lines", name)["verified"]
    helper.unlink()
    if mode == "local":
        usage = [int(x) for x in Path("usage").read_text().splitlines()]
        assert len(usage) == 2 and min(usage) > 0
        print("Live training tokens", sum(usage), flush=True)
    return thread


def replay(base, thread):
    prepare(base)
    assert not (base / "counter.py").exists()
    fresh = Path("new-" + secrets.token_hex(6) + ".txt")
    assert not fresh.exists()
    for n in (10 + secrets.randbelow(100), 5):
        fresh.write_text("hello\n" * n)
        for cmd, prompt in [("bs", f"how many lines in {fresh}?"),
                            ("actionshell", f"line count for {fresh}"),
                            ("bs", f"count lines in {fresh}")]:
            assert cli(cmd, "do", "--", prompt) == str(n)
        result = brain(thread, "run", f"count lines in {fresh}")
        assert n == len(fresh.read_bytes().splitlines())
        print(f"{fresh}: {n} lines, both clients and three shell wordings")
        assert result["text"] == str(n) and result["inference"] == result["tokens"] == 0
    for name, n in [("first.txt", 3), ("second.txt", 7)]:
        Path(name).write_text("a" * n)
        answer = cli("bs", "-c", "wc -c < " + name)
        cli("bs", "actionshellengine", "observe", "bytes", name, answer, "--consent")
    result = brain(thread, "run", f"count bytes in {fresh}")
    assert result["text"] == str(fresh.stat().st_size)
    assert result["inference"] == result["tokens"] == 0
    print("Reverse count", result["text"], "bytes")
    assert Path("calls").read_text().splitlines() == ["called", "called"]
    stats = json.loads(cli("actionshellengine", "stats"))
    assert stats["successful"] == 9, stats
    print("Two provider calls before removal. Nine verified reuses with network disabled.", stats)


def counters():
    """Strata includes server-wide counters. Other local servers may not."""
    try:
        with urlopen("http://127.0.0.1:8082/metrics", timeout=5) as response:
            totals = json.load(response)["totals"]
        return tuple(int(totals[k]) for k in ("requests", "prompt_tokens", "output_tokens"))
    except (OSError, ValueError, KeyError, TypeError):
        return None


def main():
    if sys.argv[1:] == ["--local"]:
        with tempfile.TemporaryDirectory() as tmp:
            before = os.environ.copy()
            start = counters()
            thread = train(Path(tmp), "local")
            os.environ.update(before)
            trained = counters()
            isolated(tmp, thread)
            end = counters()
            if start is not None and trained is not None and end is not None:
                print("Server deltas (requests, prompt tokens, output tokens)")
                print("Training", tuple(b-a for a,b in zip(start, trained)))
                print("Replay", tuple(b-a for a,b in zip(trained, end)))
                assert end == trained, "server counters moved during replay, check other clients"
            else:
                print("No independent server counters available")
    elif sys.argv[1:2] == ["isolated"]:
        for family in (socket.AF_INET, socket.AF_INET6):
            try:
                with socket.socket(family):
                    raise RuntimeError("Network exclusion failed")
            except OSError as error:
                print("Socket creation denied", family.name, error.errno)
        if len(sys.argv) == 4:
            replay(Path(sys.argv[2]), sys.argv[3])
        else:
            with tempfile.TemporaryDirectory() as tmp:
                replay(Path(tmp), train(Path(tmp), "fixture"))
    else:
        assert len(sys.argv) == 1
        isolated()


if __name__ == "__main__":
    main()
