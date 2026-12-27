# ⏱️ Compiler benchmarks

Measure the latency of the preview CLI on [answer.spy](../examples/answer.spy). The fixture has three functions. It is useful for tracking startup and object reuse. It cannot predict performance on a large project.

## Reproduce

Run from the repository root on Linux x86-64 with GNU binutils and GCC installed.

```bash
python3 benchmarks/build.py --runs 30
python3 benchmarks/build.py --backend opt --runs 30
cargo build --release --locked
python3 benchmarks/build.py --spy target/release/spy --runs 30
python3 benchmarks/build.py --spy target/release/spy --backend opt --runs 30
```

The [runner](build.py) discards one complete warm-up round. It measures end-to-end CLI wall time in fresh compiler processes. File editing, reading the JSON report and executing the output take place outside the timer.

| Case | Work performed | Required result |
|---|---|---|
| check | Analyze the file | Successful JSON report |
| fresh | Build into an empty project cache | Four objects compiled, process returns 42 |
| repeat | Rebuild the unchanged file | All four objects reused, process returns 42 |
| edit | Replace multiplication by two with multiplication by one | Only `double` recompiled, process returns 21 |

Each round uses a private directory so the two body versions cannot both be cached in advance. The OS filesystem cache remains enabled. The Python reference still checks all functions and links each time. The Rust compiler now reports function and link reuse.

## Historical three-function measurements before Milestone 10

Linux x86-64 under WSL, rustc 1.100.1, Python 3.15.2, GNU binutils 2.46, GCC 15.2.0. Each cell shows median / nearest-rank p95 in milliseconds across 30 measured rounds per driver and backend. The release build of the compiler happens before timing.

| Case | Rust direct | Python direct | Rust opt | Python opt |
|---|---:|---:|---:|---:|
| Check | 1.54 / 2.07 | 68.51 / 80.37 | 1.64 / 2.13 | 67.83 / 94.31 |
| Fresh | 16.71 / 27.18 | 85.63 / 112.25 | 75.00 / 81.73 | 141.14 / 173.74 |
| Repeat | 6.53 / 10.68 | 75.83 / 96.10 | 8.89 / 10.05 | 75.80 / 108.66 |
| Edit | 9.03 / 12.61 | 79.22 / 113.28 | 29.93 / 32.54 | 94.06 / 129.14 |

Each driver's check uses the same frontend regardless of backend. Differences across its two check runs reflect system noise. This tiny workload includes process startup, which accounts for part of the difference between drivers. It measures neither generated program throughput nor large-project performance. Report hardware, revision, flags and cache state when publishing new results.

## ⚡ Milestone 10 edit benchmark

[Incremental runner](incremental.py) generates an entry module and a library with a private loop, a public wrapper and 16 independent workers. Adding 98 caller modules exercises a 100-module project with 117 functions. All measurements use new CLI processes. The optional baseline is a release binary built from Milestone 9 at [4870840](https://github.com/babar-xagi/SuperPython/commit/48708406b61cf246975f03c4c69488ee55f5f2f4).

```bash
cargo build --locked --release
python3 benchmarks/incremental.py --runs 30
python3 benchmarks/incremental.py --backend opt --runs 30
python3 benchmarks/incremental.py --clients 98 --runs 30
# Append --baseline /path/to/spy-m9 to compare binaries in alternating order.
```

Each tool gets an untimed warm-up. Each measured round starts in a new temporary directory and keeps the OS filesystem cache enabled. The timer covers the build subprocess, including JSON output, through termination. Source generation, mutation, report validation and native execution are outside the timer. The runner fails on unexpected exit codes or cache decisions. CI uses one measured round per backend without latency thresholds.

| Scenario | Functions checked / reused in 2 modules | Checked / reused in 100 modules | New objects (2 / 100 modules) | Linked | Exit |
|---|---:|---:|---:|---|---:|
| Fresh | 19 / 0 | 117 / 0 | 20 / 118 | Yes | 41 |
| Unchanged | 0 / 19 | 0 / 117 | 0 / 0 | No | 41 |
| Private loop limit 41 → 42 | 1 / 18 | 1 / 116 | 1 / 1 | Yes | 42 |
| Public postcondition 99 → 98 | 2 / 17 | 100 / 17 | 0 / 0 | No | 42 |

### Local results

Windows Subsystem for Linux 2, Linux x86-64, Intel Core i5-10210U, 8 logical CPUs, approximately 15.4 GiB guest RAM. Rust 1.101.0 release builds, Python 3.15.2, GNU binutils 2.46 and GCC 15.2.0. Both versions used default safety checks. M9 schedules native compilation serially. M10 used the default four workers. Each cell reports median / nearest-rank p95 in milliseconds for 30 measured rounds, with zero failed checks across the three comparisons.

| Modules and backend | Build | Fresh | Unchanged | Private edit | Contract edit |
|---|---|---:|---:|---:|---:|
| 2 direct | M9 | 65.12 / 78.58 | 10.89 / 13.05 | 13.53 / 16.28 | 10.86 / 12.68 |
| 2 direct | M10 | 29.19 / 34.84 | 2.50 / 4.08 | 12.54 / 15.40 | 5.14 / 6.72 |
| 2 opt | M9 | 377.32 / 510.52 | 10.55 / 14.76 | 29.06 / 35.64 | 11.19 / 14.01 |
| 2 opt | M10 | 138.05 / 188.35 | 2.51 / 3.53 | 30.67 / 35.49 | 4.63 / 7.24 |
| 100 direct | M9 | 365.17 / 472.30 | 22.81 / 32.19 | 26.48 / 33.12 | 24.10 / 32.89 |
| 100 direct | M10 | 133.02 / 196.45 | 7.63 / 10.12 | 31.49 / 46.94 | 13.56 / 24.99 |

Unchanged builds and contract edits consistently improved in these runs. Private edits still require linking. Their median increased by 5.01 ms on the 100-module direct workload and 1.61 ms on the two-module optimized workload. The runner measures total latency and does not isolate the cost of individual phases. These figures describe this host and fixture only.
