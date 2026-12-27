# 🛠️ Developer guide

The [Rust incremental compiler](incremental.md) tracks checked functions, native objects and link receipts. The Python reference cache is described below.

Start with the [Rust compiler walkthrough](rust-compiler.md) for the native `spy` CLI. This page documents the Python reference and the shared P0 instruction format. The [specification](../specification.md) also describes later milestones. Keep future features out of the runnable user examples until their tests pass.

See [generic collection lowering](generic-collections.md) for specialization, move-only calls and regional growth. See [collection and file internals](collections.md) for owner checks, iteration and allocator rollback. See [standard library internals](standard-library.md) for additional scalars, static text and Linux helpers.

See [data and modules](data-and-modules.md) for resolution, specialization, layout and multi-origin returns.

See [regions and effects](regions-and-effects.md) for the Rust allocator IR, lifetime checks and `spy explain` report fields.

## Run a development checkout

On Linux x86-64 use Python 3.10+, GNU binutils and GCC. Zig is optional for the AArch64 test. From the repository root, run these commands.

```bash
python3 -m unittest discover -s tests -v
python3 spc.py ir examples/answer.spy --json
python3 spc.py build examples/answer.spy --backend direct --json
python3 spc.py build examples/answer.spy --backend opt --json
```

The test suite uses temporary output directories. A skipped cross-build test indicates that Zig is missing. Its assertion checks the ELF target header. It does not run an ARM binary.

## How a program becomes an executable

```mermaid
flowchart TD
    A[Source file] --> B[CLI and AST parser]
    B --> C[Signatures and contracts]
    C --> D[Range analysis and IR slots]
    D --> E[Check call graph]
    E --> F[x86-64 assembly]
    E --> G[C11]
    F --> H[GNU assembler]
    G --> I[GCC or Zig CC]
    H --> J[Object cache]
    I --> J
    J --> K[Link with Linux entry shim]
```

| Module | Responsibility |
|---|---|
| [spc.py](../../spc.py) and [cli.py](../../compiler/cli.py) | Entry point, file validation, inspection commands and diagnostic serialization |
| [frontend.py](../../compiler/frontend.py) | Whitelist syntax, resolve calls, check every function and reject recursion |
| [ranges.py](../../compiler/ranges.py) | Inclusive intervals, branch restrictions and conservative arithmetic bounds |
| [x86_64.py](../../compiler/backends/x86_64.py) | System V argument registers, aligned frames and signed comparisons |
| [c11.py](../../compiler/backends/c11.py) | Per-function C with temporaries and deterministic declarations |
| [build.py](../../compiler/build.py) | Tool selection, entry shim, cache keys, temporary files and final link |

### Trace one branch

Read [guard.spy](../../examples/guard.spy) and follow `increment`. The type of `x` initially spans the entire i32 domain. The true arm of `x < 2147483647` limits its upper endpoint to 2,147,483,646. Incrementing it now fits. The false arm retains only the largest i32. Both exit with a return, so this IR needs no value merge after the branch.

The frontend records each immutable local as a slot and an interval. Each branch receives its own environment. A named alias can share a slot without sharing every refinement. This is deliberately conservative.

### IR instruction reference

| Shape | Effect |
|---|---|
| `arg dst index` | Read a positional input |
| `const dst value` | Materialize a checked i32 or a normalized boolean |
| `op dst left right` | Compute a checked arithmetic operation or signed comparison |
| `call dst function args…` | Call a statically resolved function with evaluated slots |
| `jz condition label` | Branch to the alternative when the boolean is zero |
| `label id` | Mark a function-local target |
| `ret slot` | Return the stored value |

New operations must have a type rule, a proof rule if they can fail, two emitter implementations and differential tests. Never let an unchecked operation reach an emitter. For example, division needs separate reasoning about a zero divisor and the minimum signed value divided by −1. Extending endpoint arithmetic alone would be insufficient.

### Build cache and trust

The key includes the emitted text, tool command and reported tool version. Each function and the entry shim get separate objects. With no edits, the program is still parsed, checked and linked. Cache files are trusted locally. Avoid sharing an output directory with untrusted writers. Use a new output directory after changing a toolchain in place or when investigating stale artifacts.

The driver compiles into a temporary directory on the output filesystem and then replaces completed artifacts. A failed build can leave a previous program at the output path. Consume the command status and JSON result before running the program.

### Tests and contributions

[Compiler tests](../../tests/test_compiler.py) cover negative diagnostics, boundary values, ABI arguments and cache reuse. [Example tests](../../tests/test_examples.py) cover inspection modes, public examples, unsupported targets and a deliberately weak contract. Add both accepted and rejected cases for changes to the language. Follow the [contribution guide](../../CONTRIBUTING.md) and [benchmark method](../../benchmarks/README.md).
