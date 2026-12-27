# 🧰 Command reference

Run `cargo build --release --locked`, then invoke `./target/release/spy COMMAND FILE.spy` from the root. The Python reference accepts `python3 spc.py COMMAND FILE.spy`. Both support the P0 commands in the table. The Rust compiler also supports `explain` and `graph`. The `verify` command remains planned.

| Command | Result |
|---|---|
| `check` | Analyze every function without linking |
| `ir` | Show the ordered instructions for each function |
| `asm` | Show individual x86-64 assembly units |
| `c` | Show individual C11 units |
| `explain` (Rust) | Report effects, memory, control flow and cleanup evidence without execution |
| `build` | Produce a static Linux executable. Rust reuses checked functions, objects and link outputs by default |
| `graph` (Rust) | Print resolved imports, function calls, policy references and dependents as JSON |

```bash
./target/release/spy check examples/answer.spy --json
./target/release/spy ir examples/answer.spy
./target/release/spy asm examples/answer.spy
./target/release/spy c examples/answer.spy
```

## 🔎 Rust inspection and allocation policy

```bash
./target/release/spy explain examples/arena.spy --function work --json
./target/release/spy check examples/answer.spy --deny-alloc
```

`--function NAME` limits the report to one definition after checking the entire file. `--deny-alloc` rejects a required `alloc` effect in `main`, including calls, conservative callee contracts, deferred cleanup and suballocations. See [regions and effects](regions-and-effects.md).

Inspection output includes function headings and omits the Linux entry shim. Use `build` for a runnable file.

## 📂 Rust modules

```bash
./target/release/spy build examples/modules/main.spy --source-dir examples/modules
./target/release/spy explain examples/modules/main.spy --function lib.readings.measure --json
```

The source directory defaults to the entry file’s parent. Imports resolve below that root. The checker analyzes imported definitions, and diagnostics identify their source files. Use a dotted source name for `explain`. A generic name returns all instances. Quote a single instance such as `'lib.readings.select[i32]'` in a shell. See [data and modules](data-and-modules.md).

## 🧵 Standard modules and diagnostics

Use [`std.text`, `std.io` and `std.fs`](standard-library.md) and [`std.vec`, `std.map` and `std.string`](collections.md) through ordinary imports. Both x86-64 backends need GCC when compiling runtime helpers. The AArch64 optimized build uses Zig CC. Human diagnostics include a source excerpt when available. `--json --context` adds a `context` object with `source_line`, `caret_column` and `byte_offset` without changing the default JSON format.

## Build options

```bash
./target/release/spy build examples/answer.spy
./target/release/spy build examples/answer.spy --backend opt --json
./target/release/spy build examples/answer.spy --backend opt --target aarch64
```

| Target | Backend | Toolchain | Default output |
|---|---|---|---|
| `x86_64` | `direct` | GNU as and ld | `build/x86_64/direct/program` |
| `x86_64` | `opt` | GCC at -O2 and GNU ld | `build/x86_64/opt/program` |
| `aarch64` | `opt` | Zig CC | `build/aarch64/opt/program` |

Target and backend options control `build`. Rust `explain --json` records the selected target and backend without invoking the toolchain. To inspect the cross-build use `file build/aarch64/opt/program`. Run it only with compatible ARM64 hardware or an emulator.

A new successful link replaces the program at the same path. Give different projects separate `--out-dir` values. A failed build may leave a previous binary on disk. Check build success before launching anything.

## JSON and errors

`--json` emits a single JSON result on stdout after argument parsing. Successful results contain `ok` and `functions`. The `ir`, `asm` and `c` commands add `units`. Rust `explain` returns a source revision and per-function effects and evidence. Builds add `binary`, `compiled` and `reused`. The entry shim counts as one object. The Rust [incremental build guide](incremental.md) covers `--jobs`, `--no-incremental`, `check --incremental` and the nested `incremental` report. The Python reference rechecks and relinks each time.

| Exit | Meaning |
|---|---|
| 0 | Compiler command succeeded |
| 1 | Source, file or build error. JSON includes `message` and coordinates when available |
| 2 | Invalid command syntax. Argument parsing prints usage on stderr |

A missing tool error identifies the executable to put on PATH. For an invalid target combination, use `--backend opt` with AArch64. An external assembler or linker may also print its own diagnostic on stderr.

[Back to user guide](README.md)
