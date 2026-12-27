#!/usr/bin/env python3
"""Measure CLI latency and verify incremental decisions on a generated edit trace."""

import argparse
import json
import math
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def module(count, limit, bound):
    def function(name, iterations, contract):
        return (
            f"def {name}() -> i32 effects():\n"
            f"    ensures(result <= {contract})\n"
            "    var total = 0\n"
            f"    for i in 0..{iterations}:\n"
            "        total = total + 1\n"
            "    return total\n"
        )

    return (
        function("compute", limit, 90)
        + "pub def leaf() -> i32 effects():\n"
        + f"    ensures(result <= {bound})\n"
        + "    return compute()\n"
    ) + "".join(
        function(f"worker{i}", 80 + i % 16, 100) for i in range(count)
    )


def run_trace(exe, args, current):
    with tempfile.TemporaryDirectory(prefix="spy-incremental-") as root:
        path = Path(root)
        imports = ""
        for i in range(args.clients):
            imports += f"import client{i}\n"
            (path / f"client{i}.spy").write_text(
                "import work\ndef measure() -> i32:\n    return work.leaf()\n"
            )
        (path / "main.spy").write_text(
            imports + "import work\ndef main() -> i32:\n    return work.leaf()\n"
        )
        cmd = [exe, "build", "main.spy", "--backend", args.backend, "--json"]
        if current and args.jobs:
            cmd.extend(["--jobs", str(args.jobs)])
        times = {}
        total = args.functions + args.clients + 3  # includes compute, leaf, main
        for name, limit, bound, proofs, objects, link in [
            ("fresh", 41, 99, total, total + 1, True),
            ("unchanged", 41, 99, 0, 0, False),
            ("body", 42, 99, 1, 1, True),
            ("contract", 42, 98, 2 + args.clients, 0, False),
        ]:
            if name != "unchanged":
                (path / "work.spy").write_text(module(args.functions, limit, bound))
            start = time.perf_counter_ns()
            proc = subprocess.run(cmd, cwd=root, capture_output=True)
            times[name] = (time.perf_counter_ns() - start) / 1e6
            if proc.returncode:
                raise RuntimeError((cmd, proc.stdout, proc.stderr))
            result = json.loads(proc.stdout)
            status = subprocess.run([result["binary"]], cwd=root).returncode
            if status != limit or len(result["compiled"]) != objects:
                raise RuntimeError((name, status, result))
            if current:
                report = result["incremental"]
                if not (
                    len(report["checked"]) == proofs
                    and len(report["reused"]) == total - proofs
                    and report["linked"] == link
                    and report["exact"] == (name == "unchanged")
                ):
                    raise RuntimeError((name, report))
        return times


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--spy", type=Path, default=Path("target/release/spy"))
    parser.add_argument("--baseline", type=Path, help="optional Milestone 9 executable")
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--functions", type=int, default=16, help="private workers")
    parser.add_argument("--clients", type=int, default=0, help="extra caller modules")
    parser.add_argument("--backend", choices=["direct", "opt"], default="direct")
    parser.add_argument("--jobs", type=int, choices=range(1, 65), metavar="N")
    args = parser.parse_args()
    if args.runs < 1 or min(args.functions, args.clients) < 0:
        parser.error("runs must be positive and counts nonnegative")
    tools = [("current", args.spy.resolve())]
    if args.baseline:
        tools.append(("baseline", args.baseline.resolve()))
    samples = {label: [] for label, _ in tools}
    print(platform.platform(), args)
    # Discard one warm-up per tool. Alternate order to reduce time drift.
    for i in range(args.runs + 1):
        for label, exe in tools:
            times = run_trace(exe, args, label == "current")
            if i:
                samples[label].append(times)
        tools.reverse()
    print("tool       scenario      median_ms    p95_ms")
    for label, rows in samples.items():
        for name in rows[0]:
            values = sorted(row[name] for row in rows)
            p95 = values[math.ceil(0.95 * len(values)) - 1]
            print(f"{label:10} {name:12} {statistics.median(values):10.2f} {p95:9.2f}")
    print("All exit codes and cache decisions verified.")


if __name__ == "__main__":
    main()
