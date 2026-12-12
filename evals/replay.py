"""Compare three routing policies on observed outcomes only. No live exploration."""
from collections import defaultdict
import math
import random
from statistics import mean

ARMS = ("provider", "memory", "skills", "full")


def choose(rule, history, rng):
    if rule == "deterministic":
        return "full"
    if rule == "bandit":
        # Thompson sampling for correctness, conditional mean for latency.
        def utility(arm):
            samples = history[arm]
            successes = sum(ok for ok, _ in samples)
            p = rng.betavariate(1+successes, 1+len(samples)-successes)
            us = mean(cost for _, cost in samples) if samples else 0
            return p / (1 + us / 1000)
        return max(ARMS, key=utility)
    # Minimize observed latency subject to verified success. Cold contexts
    # always use the guarded deterministic route.
    if not any(history.values()):
        return "full"
    def score(arm):
        rows = history[arm]
        return (mean(not ok for ok, _ in rows), mean(t for _, t in rows)) if rows else (1, math.inf)
    return min(ARMS, key=score)


def compare(traces, split, seed):
    assert all(len(traces[arm]) == len(traces["full"]) for arm in ARMS)
    for rule in ("deterministic", "adaptive", "bandit"):
        rng = random.Random(seed)
        history = defaultdict(lambda: defaultdict(list))
        us = successes = reused = 0
        for rows in zip(*(traces[arm] for arm in ARMS), strict=True):
            assert len({row[:3] for row in rows}) == 1
            i, kind, op = rows[0][:3]
            # Context uses only information available before selection.
            key = op if kind in ("ordinary", "missing") else "other"
            if i < split:
                for arm, row in zip(ARMS, rows, strict=True):
                    history[key][arm].append((row[4], row[5]/1000))
                continue
            arm = choose(rule, history[key], rng)
            row = rows[ARMS.index(arm)]
            successes += int(row[4])
            reused += int(row[3])
            us += row[5]/1000
            history[key][arm].append((row[4], row[5]/1000))
        yield dict(policy=rule, verified=successes, reuses=reused, elapsed_ms=round(us/1000, 3))
