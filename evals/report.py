"""Check the evidence and print aggregate results from a complete v2 experiment."""
from collections import defaultdict
import json
from pathlib import Path
from statistics import median
import sys


MODES = ["provider", "memory", "skills", "full"]
POLICIES = ["deterministic", "adaptive", "bandit"]


def check(path):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines()]
    if not rows or len({r["provider"] for r in rows}) != 1:
        raise ValueError("empty or mixed experiments")
    trials = set(range(1 + max(r["trial"] for r in rows)))
    by_arm = defaultdict(dict)
    for row in rows:
        trial = row["trial"]
        key = row.get("mode") or row["policy"]
        if row["version"] != 2 or trial in by_arm[key]:
            raise ValueError("wrong version or duplicate row")
        if key in MODES:
            validate_arm(row)
        elif key not in POLICIES or not (row["reuses"] <= row["verified"] <= row["holdout"] == 96):
            raise ValueError("invalid replay row")
        by_arm[key][trial] = row
    for key in MODES + POLICIES:
        if set(by_arm[key]) != trials:
            raise ValueError(f"missing trials for {key}")
    for trial, arm in by_arm["full"].items():
        replay = by_arm["deterministic"][trial]
        if (replay["verified"] != arm["holdout_verified"] or
                replay["reuses"] != 96 - arm["holdout_calls"]):
            raise ValueError("deterministic replay disagrees with recorded events")
    return by_arm


def validate_arm(row):
    reused = row.get("reuses", 0)
    ok = row["verified"]
    if not (0 <= reused <= ok <= row["tasks"] == 240 and
            row["calls"] + reused == 240 and
            row["corrections_needed"] == row["failures"] == 240 - ok and
            0 <= row["holdout_verified"] <= min(96, ok) and
            0 <= row["holdout_calls"] <= min(96, row["calls"]) and
            0 <= row["median_us"] <= row["p95_us"] and
            row.get("wrong_execution", 0) == 0):
        raise ValueError("invalid result accounting or an incorrect reuse")
    if row["provider"] == "offline-utilities":
        if row["tokens"] or ok != 240:
            raise ValueError("offline fixture regression")
    elif row["tokens"] <= 0 or not ok or row["tokens_per_success"] != round(row["tokens"] / ok, 3):
        raise ValueError("missing or inconsistent usage")


def summary(data):
    for name in MODES + POLICIES:
        rows = list(data[name].values())
        def values(key):
            return [r.get(key, 0) for r in rows]
        def total(key):
            return sum(values(key))
        elapsed = values("elapsed_ms")
        stats = dict(trials=len(rows), verified=total("verified"), reuses=total("reuses"),
                     verified_range=[min(values("verified")), max(values("verified"))],
                     elapsed_ms=[min(elapsed), median(elapsed), max(elapsed)])
        if name in MODES:
            stats.update(tasks=total("tasks"), corrections=total("corrections_needed"),
                         calls=total("calls"), tokens=total("tokens"), wrong=total("wrong_execution"),
                         holdout_ok=total("holdout_verified"), holdout_calls=total("holdout_calls"),
                         learning_ms=round(total("learning_ns") / 1e6, 3),
                         max_prompt_bytes=max(values("max_prompt_bytes")),
                         tokens_per_success=round(total("tokens") / total("verified"), 2)
                         if total("tokens") else None)
            for field in ["median_us", "p95_us", "lookup_median_us", "idle_kib", "peak_kib"]:
                stats[field] = median(values(field)) if field in rows[0] and rows[0][field] is not None else None
        yield name, stats


if __name__ == "__main__":
    for source in sys.argv[1:]:
        print(json.dumps(dict(summary(check(source))), indent=2))
