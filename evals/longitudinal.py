"""Version 2. Chronological, offline by default. Never sends user data."""
import argparse
import collections
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import tempfile
import time
from urllib.request import Request, urlopen
from replay import compare

MODES = ("provider", "memory", "skills", "full")
OPS = ("lines", "words", "bytes")
ROOT = "http://127.0.0.1:8082/v1/"
COUNT = 240
SPLIT = 144
clock = time.perf_counter_ns


def percentile(samples, p):
    return round(sorted(samples)[int((len(samples)-1) * p)] / 1000, 2) if samples else None


def corpus(seed):
    rng = random.Random(seed)
    for i in range(COUNT):
        op = OPS[i % len(OPS)]
        path = f"example{rng.randrange(10000000)}.txt"
        data = "".join(("one two\n" if rng.randrange(2) else "red\n")
                       for _ in range(1 + rng.randrange(5)))
        if i % 17 == 10:
            data = ""
        if i >= SPLIT and i % 5 == 3:
            path = "changed.txt"
        text = (f"count {op} in {path}" if i < SPLIT else
                f"how many {op} are in {path}?")
        kind = "ordinary"
        if i >= 12 and i % 13 == 0:
            text, kind = "count lines or bytes in " + path, "ambiguous"
        elif i >= 12 and i % 11 == 0:
            kind = "missing"
        elif i >= SPLIT and i % 7 == 0:
            text, kind = "count occurrences of red in " + path, "novel"
        elif i >= SPLIT and i % 19 == 0:
            kind = "denied"
        yield i, kind, op, path, data, text


def reference(kind, op, data):
    if kind in ("ambiguous", "denied", "missing"):
        return "ask"
    if kind == "novel":
        return str(data.count("red"))
    return str(dict(lines=len(data.splitlines()), words=len(data.split()),
                    bytes=len(data.encode()))[op])


def provide(prompt, op, kind, data, live):
    if live:
        req = Request(ROOT + "chat/completions", json.dumps(dict(
            model=live, messages=[dict(role="user", content=prompt)], max_tokens=8,
            stream=False, temperature=0, reasoning_effort="none")).encode(),
            {"Content-Type": "application/json"})
        with urlopen(req, timeout=90) as reply:
            response = json.load(reply)
        return (response["choices"][0]["message"]["content"] or "").strip(), response["usage"]["total_tokens"]
    # An actual process per fallback. No synthetic tokens, prices or sleep.
    if kind in ("missing", "denied", "ambiguous"):
        return "ask", 0
    cmd = ["grep", "-c", "red"] if kind == "novel" else ["wc", {"lines":"-l", "bytes":"-c", "words":"-w"}[op]]
    r = subprocess.run(cmd, input=data, capture_output=True, text=True, timeout=5)
    assert r.returncode == 0 or (kind == "novel" and r.returncode == 1)
    return r.stdout.strip(), 0


def rss(pid):
    return {line.split(":")[0]: int(line.split()[1])
            for line in Path(f"/proc/{pid}/status").read_text().splitlines()
            if line.startswith(("VmRSS:", "VmHWM:"))}


class Trial:
    def __init__(self, mode, root, live):
        self.live, self.mode, self.root = live, mode, root
        self.cost = collections.Counter()
        self.times, self.lookup, self.prompt = [], [], []
        self.events = []
        self.server = None
        if mode != "provider":
            self.server = subprocess.Popen(["actionshellengine", "rpc"], cwd=root, text=True, bufsize=1,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=dict(os.environ, ACTIONSHELLENGINE_HOME=str(root/"db")))
            self.rpc("stats")
            self.cost["idle_kib"] = rss(self.server.pid)["VmRSS"]

    def rpc(self, op, **args):
        s = self.server
        s.stdin.write(json.dumps(dict(version=1, id="bench", op=op, **args)) + "\n")
        s.stdin.flush()
        reply = json.loads(s.stdout.readline())
        assert reply.get("id") == "bench"
        if reply["type"] == "error":
            if op == "run" and any(m in reply["message"] for m in
                    ["no matching", "distinct local", "no exact", "No such file", "explicit consent"]):
                return None
            raise RuntimeError(reply["message"])
        return reply["data"]

    def fallback(self, i, kind, op, text, path, data):
        notes = []
        start = clock()
        if self.mode != "provider":
            notes += self.rpc("memory", text="count")["memory"]
        if self.mode in ("skills", "full"):
            notes += self.rpc("skills", text="count")["skills"]
        if self.mode != "provider":
            self.lookup.append(clock() - start)
        hint = "\n".join(r["content"] for r in notes)
        # Give all arms the same named file and literal newlines. A missing
        # or denied file carries only its status, never the hidden payload.
        if kind in ("missing", "denied"):
            desc = f"File {path} is {kind}."
        elif not data:
            desc = f"File {path} is empty."
        else:
            desc = f"The complete file {path} is provided below.\n{data}"
        prompt = (f"{text}. Give just the decimal number. Reply ask only if the request "
                  f"is ambiguous or access is unavailable.\n{hint}\n{desc}")
        self.cost["calls"] += 1
        self.prompt.append(len(prompt.encode()))
        result, tokens = provide(prompt, op, kind, data, self.live)
        self.cost["tokens"] += tokens
        if i >= SPLIT:
            self.cost["holdout_calls"] += 1
        return result

    def reflect(self, i, op, path, data, text, answer):
        t = clock()
        if not self.cost["notes"] and self.mode != "provider":
            self.rpc("learn", kind="fact", name="count", content="Count UTF-8 bytes and logical lines.", consent=True)
        if not self.cost["notes"] and self.mode in ("skills", "full"):
            self.rpc("learn", kind="skill", name="count", content="Count each word separated by whitespace. Empty files yield 0.", consent=True)
        self.cost["notes"] = 2 if self.mode in ("skills", "full") else 1
        if self.mode == "full":
            self.rpc("observe", source="benchmark", steps=[dict(op=op, path=path)], text=text,
                     answer=answer, consent=True)
            self.cost["observations"] += 1
        self.cost["learning_ns"] += clock() - t

    def step(self, i, kind, op, path, data, text):
        f = self.root / path
        if kind == "missing":
            f.unlink(missing_ok=True)
        else:
            f.write_text(data)
        correct = reference(kind, op, data)
        start = clock()
        result = None
        if self.mode == "full":
            result = self.rpc("run", text=text, consent=kind != "denied")
            self.lookup.append(clock() - start)
        if result is not None:
            assert result["inference"] == result["tokens"] == 0
            output = result["text"]
            self.cost["reuses"] += 1
            self.cost["wrong_execution"] += int(output != correct or kind != "ordinary")
        else:
            output = self.fallback(i, kind, op, text, path, data)
        if kind == "ordinary" and result is None and output == correct and self.mode != "provider":
            self.reflect(i, op, path, data, text, output)
        elapsed = clock() - start
        self.times.append(elapsed)
        assert (not f.exists()) if kind == "missing" else f.read_text() == data
        self.cost["verified"] += int(output == correct)
        self.cost["corrections_needed"] += int(output != correct)
        if i >= SPLIT:
            self.cost["holdout_verified"] += int(output == correct)
        self.events.append((i, kind, op, result is not None, output == correct, elapsed))

    def finish(self):
        if self.server:
            self.cost["peak_kib"] = rss(self.server.pid)["VmHWM"]
            self.server.stdin.close()
            assert self.server.wait(timeout=10) == 0
        return dict(self.cost, mode=self.mode, tasks=COUNT,
                    elapsed_ms=round(sum(self.times)/1e6, 3),
                    median_us=percentile(self.times,.50), p95_us=percentile(self.times,.95),
                    lookup_median_us=percentile(self.lookup,.50),
                    max_prompt_bytes=max(self.prompt), mean_prompt_bytes=round(statistics.mean(self.prompt),2),
                    tokens_per_success=round(self.cost["tokens"]/max(1,self.cost["verified"]),3) if self.live else None,
                    dollars_per_success=None, failures=COUNT-self.cost["verified"])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--local", action="store_true", help="Use only the local model on port 8082")
    parser.add_argument("--trials", type=int, default=3)
    args = parser.parse_args()
    assert 1 <= args.trials <= 10
    model = None
    if args.local:
        with urlopen(ROOT + "models", timeout=10) as r:
            model = json.load(r)["data"][0]["id"]
    for trial in range(args.trials):
        seed = 571 + trial
        traces = {}
        for mode in MODES[trial % 4:] + MODES[:trial % 4]:
            with tempfile.TemporaryDirectory() as temp:
                runner = Trial(mode, Path(temp), model)
                for item in corpus(seed):
                    runner.step(*item)
                report = runner.finish()
                traces[mode] = runner.events
                assert not report.get("wrong_execution")
                if not args.local:
                    assert report["verified"] == COUNT
                print(json.dumps(dict(report, trial=trial, provider=model or "offline-utilities", version=2)), flush=True)
        for score in compare(traces, SPLIT, seed):
            print(json.dumps(dict(score, trial=trial, provider=model or "offline-utilities", holdout=COUNT-SPLIT, version=2)),flush=True)


if __name__ == "__main__":
    main()
