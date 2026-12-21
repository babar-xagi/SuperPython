# ⏱️ Compiler benchmarks

Measure the latency of the preview CLI on [answer.spy](../examples/answer.spy). The fixture has three functions. It is useful for tracking startup and object reuse. It cannot predict performance on a large project.

## Reproduce

Run from the repository root on Linux x86-64 with GNU binutils and GCC installed.

```bash
python3 benchmarks/build.py --runs 30
python3 benchmarks/build.py --backend opt --runs 30
```

The [runner](build.py) discards one complete warm-up round. It measures end-to-end CLI wall time in fresh Python processes. File editing, reading the JSON report and executing the output take place outside the timer.

| Case | Work performed | Required result |
|---|---|---|
| check | Analyze the file | Successful JSON report |
| fresh | Build into an empty project cache | Four objects compiled, process returns 42 |
| repeat | Rebuild the unchanged file | All four objects reused, process returns 42 |
| edit | Replace multiplication by two with multiplication by one | Only `double` recompiled, process returns 21 |

Each round uses a private directory so the two body versions cannot both be cached in advance. The OS filesystem cache remains enabled. The CLI still checks all functions and invokes the linker on every build.

## Sample measurements

Linux x86-64 under WSL, Python 3.15.2, GNU binutils 2.46, GCC 15.2.0. Each cell shows median / nearest-rank p95 in milliseconds across 30 measured rounds per backend.

| Case | Direct assembly | Optimized C11 |
|---|---:|---:|
| Check | 61.75 / 76.82 | 52.88 / 80.46 |
| Fresh | 80.33 / 89.66 | 111.80 / 136.00 |
| Repeat | 67.43 / 85.74 | 61.45 / 79.28 |
| Edit | 70.92 / 88.24 | 78.82 / 107.16 |

Both check measurements run the same frontend. Their difference reflects separate runs and system noise. These figures measure compiler invocation time only. For comparisons, report hardware, revision, tool versions, flags, sample count and cache state. Keep timings out of correctness assertions.
