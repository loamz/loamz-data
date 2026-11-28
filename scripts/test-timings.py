#!/usr/bin/env python3
"""Summarize libtest JSON, including a partial log from a timed-out suite."""

import argparse
import json


def report(path, limit, show_failures):
    totals = {"passed": 0, "failed": 0, "ignored": 0}
    runtime = 0
    tests = []
    running = {}
    failures = []
    with open(path, encoding="utf-8", errors="replace") as log:
        for line in log:
            if not line.startswith("{"):
                continue
            try:
                entry = json.loads(line)
            except json.JSONDecodeError:
                continue  # The deadline may interrupt a write.
            if entry.get("type") == "suite" and "exec_time" in entry:
                for key in totals:
                    totals[key] += entry.get(key, 0)
                runtime += entry["exec_time"]
            if entry.get("type") != "test":
                continue
            name, event = entry["name"], entry["event"]
            if event == "started":
                running[name] = None
            elif event in {"ok", "failed", "ignored"}:
                running.pop(name, None)
                if "exec_time" in entry:
                    tests.append((entry["exec_time"], name))
                if event == "failed":
                    failures.append((name, entry.get("stdout", "")))

    if show_failures:
        for name, stdout in failures:
            print(f"  FAILED {name}")
            for line in stdout.splitlines()[-8:]:
                print(f"    {line}")
    if running:
        print("  Still running when the log ended, oldest first")
        for name in list(running)[:10]:
            print(f"    {name}")
    if limit and tests:
        print(f"  Slowest completed tests ({min(limit, len(tests))})")
        for seconds, name in sorted(tests, reverse=True)[:limit]:
            print(f"    {seconds:8.3f}s  {name}")
    print(
        f"  tests: {totals['passed']} passed, {totals['failed']} failed, "
        f"{totals['ignored']} ignored ({runtime:.2f}s in completed suites)"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log")
    parser.add_argument("--slowest", type=int, default=0)
    parser.add_argument("--failures", action="store_true")
    args = parser.parse_args()
    report(args.log, args.slowest, args.failures)
