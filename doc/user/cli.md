# 🧰 Command reference

Invoke `python3 spc.py COMMAND FILE.spy` from the project root. Use `--help` for the current options. The planned `spy` command in the specification is separate from this preview.

| Command | Result |
|---|---|
| `check` | Analyze every function without linking |
| `ir` | Show the ordered instructions for each function |
| `asm` | Show individual x86-64 assembly units |
| `c` | Show individual C11 units |
| `build` | Compile and link a static Linux executable |

```bash
python3 spc.py check examples/answer.spy --json
python3 spc.py ir examples/answer.spy
python3 spc.py asm examples/answer.spy
python3 spc.py c examples/answer.spy
```

Inspection output includes function headings and omits the Linux entry shim. Use `build` for a runnable file.

## Build options

```bash
python3 spc.py build examples/answer.spy
python3 spc.py build examples/answer.spy --backend opt --json
python3 spc.py build examples/answer.spy --backend opt --target aarch64
```

| Target | Backend | Toolchain | Default output |
|---|---|---|---|
| `x86_64` | `direct` | GNU as and ld | `build/x86_64/direct/program` |
| `x86_64` | `opt` | GCC at -O2 and GNU ld | `build/x86_64/opt/program` |
| `aarch64` | `opt` | Zig CC | `build/aarch64/opt/program` |

Target and backend options apply to `build`. To inspect the cross-build use `file build/aarch64/opt/program`. Run it only with compatible ARM64 hardware or an emulator.

A new successful link replaces the program at the same path. Give different projects separate `--out-dir` values. A failed build may leave a previous binary on disk. Check build success before launching anything.

## JSON and errors

`--json` emits a single JSON result on stdout after argument parsing. Successful results contain `ok` and `functions`. Inspections add `units`. Builds add `binary`, `compiled` and `reused`. The entry shim counts as one object. The frontend still checks every function and the linker still runs on a cache hit.

| Exit | Meaning |
|---|---|
| 0 | Compiler command succeeded |
| 1 | Source, file or build error. JSON includes `message` and coordinates when available |
| 2 | Invalid command syntax. Argument parsing prints usage on stderr |

A missing tool error identifies the executable to put on PATH. For an invalid target combination, use `--backend opt` with AArch64. An external assembler or linker may also print its own diagnostic on stderr.

[Back to user guide](README.md)
