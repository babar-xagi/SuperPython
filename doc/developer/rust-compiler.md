# 🦀 Rust compiler guide

The `spy` binary implements the P0 scalar language directly in Rust. It reads a single `.spy` file, checks every definition and emits a freestanding Linux program. The Python preview is retained as a separate executable reference for tests. You can build and run the Rust CLI without Python.

## Build and use

Use a current stable Rust toolchain with Cargo, GNU binutils and GCC on x86-64 Linux. First-time Cargo builds need the locked dependencies in the cache or access to crates.io. Zig CC is optional for AArch64. From the repository root, run these commands.

```bash
cargo build --release --locked
SPY=./target/release/spy
"$SPY" --version
"$SPY" check examples/answer.spy --json
"$SPY" ir examples/guard.spy
"$SPY" build examples/answer.spy --out-dir build/demo
status=0
./build/demo/x86_64/direct/program || status=$?
echo "$status"  # 42
```

Here `--release` optimizes the Rust compiler itself. For a program optimized through GCC, pass `--backend opt` to `spy build`. Each program written to the same output root, target and backend replaces the previous program after a successful link.

```bash
"$SPY" build examples/answer.spy --backend opt --json
"$SPY" build examples/answer.spy --backend opt --target aarch64
file build/aarch64/opt/program
```

The cross-build uses `zig cc` with `aarch64-linux-musl`. It requires Zig on PATH. The ARM64 header test only identifies the ELF target. Execution requires an appropriate device or emulator.

## Follow a compilation

| Module | Implementation responsibility |
|---|---|
| [main.rs](../../src/main.rs) | Parse CLI options and construct human or JSON results. Reject other file extensions before loading source |
| [lexer.rs](../../src/lexer.rs) | Scan ASCII tokens, physical lines, comments and indentation. Suppress logical newlines inside parentheses |
| [parser.rs](../../src/parser.rs) | Parse typed function headers, literal contracts and terminating suites. Use precedence climbing for integer expressions |
| [syntax.rs](../../src/syntax.rs) | Store one-based source positions, operators, typed declarations and syntax nodes |
| [check.rs](../../src/check.rs) | Collect signatures, propagate closed intervals, check returns and calls, lower statements to value slots and reject recursive cycles |
| [emit.rs](../../src/emit.rs) | Render the slot IR, System V x86-64 assembly or freestanding C11 |
| [build.rs](../../src/build.rs) | Select tools, generate the entry shim, reuse function objects and atomically publish the linked executable |

The compiler forbids unsafe Rust. Its interval checker uses signed 64-bit intermediates because the product of two valid signed 32-bit inputs fits that domain. It checks each operation before its result can become an input to another operation. A comparison such as `x < 2147483647` narrows the true branch only. Inspect [guard.spy](../../examples/guard.spy) and [overflow.spy](../../examples/overflow.spy) to see the difference.

For a call the compiler checks arguments against declared input bounds, then uses only the declared return bounds. A stricter contract can therefore invalidate a client even if the client's instructions would be unchanged. The object cache is consulted only after successful analysis. Each invocation still parses, checks and links. Cache entries depend on emitted content, flags, compilation tool and reported version. Use a private output directory.

## Compatibility and limits

The Rust parser follows the documented P0 subset rather than all syntax accepted by Python's AST parser. Use four spaces, ASCII names, explicitly typed immutable locals and terminal branches with both arms returning. P0 has up to six parameters, integer literals in decimal, binary or hexadecimal, ordinary integer comparisons and checked `+`, `-`, `*`. The Rust parser limits excessive nesting and expression chains. Reserved names and malformed indentation can yield different diagnostics from the reference.

The Rust CLI does not yet implement Edition 1 ownership, arrays, dynamic allocation, general loops, effect checking, LLVM, CUDA, or the planned `spy explain` command. Successful range analysis proves specific bounds and does not establish algorithm correctness.

## Verify a change

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
python3 -m unittest discover -s tests -v
python3 tests/parity.py target/release/spy
python3 benchmarks/build.py --spy target/release/spy --runs 30
```

[Native tests](../../tests/native.rs) drive the compiled CLI without a Python dependency. [Parity tests](../../tests/parity.py) compare JSON reports from independent compilers, including the ordered IR and both textual backends for accepted programs, and positions and messages for rejected cases. Extend both suites when changing a P0 rule. Keep future profile tests separate from the P0 reference.

[User guide](../user/README.md) · [Architecture](README.md) · [Benchmark method](../../benchmarks/README.md)
