# ⚡ Incremental builds

The Rust compiler remembers successful checks and native outputs across CLI invocations. Use a private output directory for each program. The Python reference has its own object cache.

## Try a one-function edit

Run from the checkout on x86-64 Linux. The commands copy the example so your original stays intact.

```bash
cargo build --release --locked
SPY=./target/release/spy
mkdir -p build/tutorial
cp examples/answer.spy build/tutorial/main.spy
"$SPY" build build/tutorial/main.spy --out-dir build/tutorial --json
"$SPY" build build/tutorial/main.spy --out-dir build/tutorial --json
sed -i 's/x \* 2/x * 1/' build/tutorial/main.spy
"$SPY" build build/tutorial/main.spy --out-dir build/tutorial --json
sed -i 's/x <= 100/x <= 99/' build/tutorial/main.spy
"$SPY" build build/tutorial/main.spy --out-dir build/tutorial --json
```

Starting with an empty output directory, expect these decisions.

| Step | Functions checked | Objects compiled | Linked | Program exit |
|---|---|---|---|---|
| First build | `double`, `delta`, `main` | Three functions and `_start` | Yes | 42 |
| Repeat | None | None | No | 42 |
| Change multiplication | `double` | `double` | Yes | 21 |
| Tighten the upper bound to 99 | `double`, `main` | None | No | 21 |

Try tightening the bound again to 20. The call `double(21)` in `main` fails verification, even though the generated multiplication would be identical. A failed build can leave the previous executable in place. Always check the build status before running it.

## 🔎 Find dependencies

```bash
./target/release/spy graph examples/modules/main.spy --json
./target/release/spy graph examples/custom.spy
./target/release/spy check examples/answer.spy --incremental --json
./target/release/spy build examples/answer.spy -j 2 --json
./target/release/spy build examples/answer.spy --no-incremental
```

- `graph` prints JSON for a successfully checked project. `modules` lists imports by source file. `functions` shows the file, published effects, resolved calls and allocator policies for each concrete function. `dependents` points from a callee or policy back to its immediate users. For example, `lib.readings.select[bool]` has `main` as a dependent. Add `--json` for machine-readable errors too.
- `check` normally runs from scratch without writing files. `check --incremental` shares checked functions with `build` in the same output directory. It never invokes a native tool. Inspection commands always analyze the current project independently.
- `build` enables reuse by default. `--jobs N` or `-j N` limits simultaneous native object jobs to 1–64. The default uses up to four available CPUs. Use `-j 1` to run serially.
- `build --no-incremental` bypasses previous proofs, objects and link results and refreshes them on success. Use a fresh `--out-dir` for an isolated build.

## 📊 Read the report

In build JSON, `compiled` lists new objects and `reused` counts reused objects, including the entry shim and any runtime helpers. The nested `incremental` fields describe a different stage.

| Field | Meaning |
|---|---|
| `checked`, `reused` | Lists of compiler function symbols checked locally or reused |
| `invalidated` | Reason per checked symbol, such as `cold`, `definition`, `interface double` or `layout or specialization set` |
| `exact` | Source, build settings, tool identity and native outputs matched a previous successful build |
| `linked` | The linker actually ran |
| `stored` | Semantic snapshot available after a non-exact run. A write failure can leave this false |

Every command reads and parses imports again. Moving lines can invalidate unchanged functions because source positions are part of the checks. Changing shared layouts or generic candidate sets can invalidate a whole project. A clean build can still be faster than loading cached state for a very small check.

## 🧰 Cache hygiene

The default output root is `build/`. Keep it local and writable only by trusted users. Checksums detect damage, but anyone who can replace cache data can also change its checksums. Use separate roots for different programs or concurrent revisions. Refresh after changes inside an SDK or a wrapper's configuration. Old objects accumulate until you retire the output directory. See the [implementation](../developer/incremental.md) and [benchmark results](../../benchmarks/README.md).
