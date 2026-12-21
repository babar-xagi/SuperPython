"""Measure CLI latency. Verify cache behavior and output outside the timed region."""

import argparse
import json
import math
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def measure(
    driver: list[str], source: Path, out: Path, mode: str, backend: str, expected: int
) -> float:
    command = [
        *driver,
        "check" if mode == "check" else "build",
        str(source),
        "--out-dir",
        str(out),
        "--backend",
        backend,
        "--json",
    ]
    start = time.perf_counter_ns()
    raw = subprocess.check_output(command)
    elapsed = (time.perf_counter_ns() - start) / 1_000_000
    report = json.loads(raw)
    if mode != "check":
        compiled = {
            "fresh": ["_start", "double", "delta", "main"],
            "repeat": [],
            "edit": ["double"],
        }[mode]
        if report["compiled"] != compiled or report["reused"] != 4 - len(compiled):
            raise RuntimeError(f"Unexpected object cache behavior in {mode}: {report}")
        status = subprocess.run([report["binary"]], check=False).returncode
        if status != expected:
            raise RuntimeError(f"{mode} returned {status}, expected {expected}")
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--backend", choices=["direct", "opt"], default="direct")
    parser.add_argument(
        "--spy", type=Path, help="benchmark a prebuilt Rust spy executable"
    )
    args = parser.parse_args()
    driver = (
        [str(args.spy.resolve())]
        if args.spy
        else [sys.executable, str(ROOT / "spc.py")]
    )
    identity = (
        subprocess.check_output(driver + ["--version"], text=True).strip()
        if args.spy
        else f"Python {platform.python_version()}"
    )
    if args.runs < 1:
        parser.error("--runs must be positive")
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        parser.error("benchmark execution requires Linux x86-64")
    original = (ROOT / "examples/answer.spy").read_text()
    changed = original.replace("x * 2", "x * 1")
    samples = {key: [] for key in ("check", "fresh", "repeat", "edit")}
    with tempfile.TemporaryDirectory() as td:
        source = Path(td) / "sample.spy"
        # Begin every round with a distinct empty object cache. Otherwise
        # toggling between two versions eventually reuses both of them.
        for index in range(args.runs + 1):
            out = Path(td) / str(index)
            source.write_text(original)
            for mode, timings in samples.items():
                if mode == "edit":
                    source.write_text(changed)
                elapsed = measure(
                    driver,
                    source,
                    out,
                    mode,
                    args.backend,
                    21 if mode == "edit" else 42,
                )
                if index:  # Discard one complete warm-up round.
                    timings.append(elapsed)
    print(
        f"Linux {platform.machine()} | {identity} | {args.backend} | {args.runs} runs"
    )
    for key, values in samples.items():
        p95 = sorted(values)[math.ceil(len(values) * 0.95) - 1]
        print(f"{key:8} median {statistics.median(values):8.2f} ms   p95 {p95:8.2f} ms")


if __name__ == "__main__":
    main()
