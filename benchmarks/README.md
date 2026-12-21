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

Each round uses a private directory so the two body versions cannot both be cached in advance. The OS filesystem cache remains enabled. The CLI still checks all functions and invokes the linker on every build.

## Sample measurements

Linux x86-64 under WSL, rustc 1.100.1, Python 3.15.2, GNU binutils 2.46, GCC 15.2.0. Each cell shows median / nearest-rank p95 in milliseconds across 30 measured rounds per driver and backend. The release build of the compiler happens before timing.

| Case | Rust direct | Python direct | Rust opt | Python opt |
|---|---:|---:|---:|---:|
| Check | 1.54 / 2.07 | 68.51 / 80.37 | 1.64 / 2.13 | 67.83 / 94.31 |
| Fresh | 16.71 / 27.18 | 85.63 / 112.25 | 75.00 / 81.73 | 141.14 / 173.74 |
| Repeat | 6.53 / 10.68 | 75.83 / 96.10 | 8.89 / 10.05 | 75.80 / 108.66 |
| Edit | 9.03 / 12.61 | 79.22 / 113.28 | 29.93 / 32.54 | 94.06 / 129.14 |

Each driver's check uses the same frontend regardless of backend. Differences across its two check runs reflect system noise. This tiny workload includes process startup, which accounts for part of the difference between drivers. It measures neither generated program throughput nor large-project performance. Report hardware, revision, flags and cache state when publishing new results.
