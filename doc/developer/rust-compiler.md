# 🦀 Rust compiler guide

The `spy` binary implements P0, [arrays and control flow](../user/arrays-and-loops.md) and [typed errors](../user/typed-errors.md) directly in Rust. It reads a single `.spy` file, checks every definition and emits a freestanding Linux program. The Python preview is retained as a separate executable reference for tests. You can build and run the Rust CLI without Python.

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
| [lexer.rs](../../src/lexer.rs) | Scan ASCII tokens, physical lines, comments and indentation. Suppress logical newlines inside matched parentheses and brackets |
| [parser.rs](../../src/parser.rs) | Parse typed function headers, literal contracts and nested statement suites. Use precedence climbing for integer expressions |
| [syntax.rs](../../src/syntax.rs) | Store one-based source positions, operators, typed declarations and syntax nodes |
| [check.rs](../../src/check.rs) | Collect contracts, define instructions and reject recursive cycles |
| [check/lower.rs](../../src/check/lower.rs) | Check types, scopes, loans and structural returns. Lower each body once |
| [check/flow.rs](../../src/check/flow.rs) | Verify reachable arithmetic, bounds, calls and returns over the instruction graph |
| [emit.rs](../../src/emit.rs) | Render the slot IR, System V x86-64 assembly or freestanding C11 |
| [build.rs](../../src/build.rs) | Select tools, generate the entry shim, reuse function objects and atomically publish the linked executable |

The compiler forbids unsafe Rust. Its interval checker uses signed 64-bit intermediates because the product of two valid signed 32-bit inputs fits that domain. It checks each operation before its result can become an input to another operation. A comparison such as `x < 2147483647` narrows the true branch and its complement. Inspect [guard.spy](../../examples/guard.spy) and [overflow.spy](../../examples/overflow.spy) to see the difference.

For a call the compiler checks arguments against declared input bounds, then uses only the declared return bounds. A stricter contract can therefore invalidate a client even if the client's instructions would be unchanged. The object cache is consulted only after successful analysis. Each invocation still parses, checks and links. Cache entries depend on emitted content, flags, compilation tool and reported version. Use a private output directory.

## 🔁 Follow a loop through the compiler

Run `./target/release/spy ir examples/window.spy --json`. The same branch targets appear in assembly and C. The following graph shows the first loop after evaluating its two endpoints.

```mermaid
flowchart TD
    A[Initialize index and capture limit] --> B{index < limit}
    B -->|false| F[After loop]
    B -->|true| C[Body]
    C -->|break| F
    C -->|normal or continue| D[Increment index]
    D --> B
    C -->|return| E[Function exit]
```

A `while` loop goes straight to the test on `continue`. Each nested loop supplies its own pair of targets. A conditional arm that ends in a transfer contributes no fallthrough edge. The scope map is cloned when entering a block. Outer mutable bindings keep their slot identity, and declarations inside that block cannot escape.

### Additional JSON IR operations

The [P0 operations](README.md#ir-instruction-reference) retain their original serialization. In the following rows, `base` identifies the backing allocation. Offset, length, index and endpoints are slot numbers.

| Shape | Effect |
|---|---|
| `copy dst src` | Initialize a distinct scalar slot |
| `set dst src` | Replace the value in an existing slot |
| `jump label` | Transfer unconditionally |
| `array base [items…]` | Copy the evaluated elements into consecutive local cells |
| `slice base offset len parentOffset parentLen lo hi` | Prove the range, then compute absolute offset and relative length |
| `load dst base offset len index` | Read a checked element |
| `store base offset len index src` | Write a checked element |

A whole-array loan reuses the original descriptor. The lowerer checks access against the backing identity, including loans from subranges. Lengths are immutable. Both backends place element zero at the lowest address, with four bytes per element. C11 uses an automatic `int` array. Both reserve one inaccessible placeholder for a zero-length array. These internal representations define no external ABI for arrays.

### Flow checks

1. Start parameters at their declared contract bounds. Each array cell has its own interval. Scalar reassignment replaces its old interval. A store to one known cell does the same. A store to one of several possible cells joins the incoming value with each candidate's previous interval.
2. Process pending instruction offsets in ascending order. Join incoming states pointwise. An immediately preceding comparison narrows both operands on the true and false edges. A saved boolean cannot refine an operand after mutation.
3. Verify `0 <= lo <= hi <= parent length` before constructing a slice. Each later load and store must fit the slice's own length. The backing capacity further limits possible cells when interval analysis loses the correlation between offset and length.
4. Process the first 128 backward transfers per header directly. Then record an invariant and widen expanding endpoints to type limits until the next state is covered. An intermediate `i32::MAX - 1` threshold preserves the [outer counter proof](collections.md) in nested loops. This budget affects analysis precision. Executables still contain real loops with no iteration cap. A long accumulation can be rejected even when mathematically safe.
5. Check preconditions at calls and postconditions at reachable returns. Each instruction has a source position. Arguments retain their individual positions. A failed proof stops compilation before object lookup.

## 🧩 Tagged values and explicit failure edges

Inspect `./target/release/spy ir examples/checked.spy --json`. In `calculate` each `try` adds one possible early return. The [tagged lowerer](../../src/check/lower/tagged.rs) evaluates a subject once and emits ordinary labels, jumps and returns. Only the corresponding branch extracts its payload.

```mermaid
flowchart TD
    A[checked_add] --> B{Success?}
    B -->|no| C[Return err with Overflow]
    B -->|yes| D[Extract sum]
    D --> E[checked_div]
    E --> F{Success?}
    F -->|no| G[Return err with Arithmetic]
    F -->|yes| H[Return ok with quotient]
```

| JSON operation | Meaning |
|---|---|
| `pack dst present value` | Construct a tagged value. Success and presence use tag 1. Failure and absence use tag 0 |
| `jz_tag src label` | Branch to the failure or absence arm |
| `payload dst src` | Extract the active payload with its variant's type |
| `get dst base offset len i` | Check the signed index against the logical length before reading storage |
| `checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `checked_rem` | Take destination and two input slots and produce a tagged result |

**Checking.** [handling.rs](../../src/check/handling.rs) tracks pending Result slots with a forward worklist. A join takes the union. A second definition cannot overwrite a pending value. Passing, copying or returning transfers responsibility. A match or try consumes the obligation at its tag test. A return with another obligation still pending is rejected. The pass follows both structural edges even for constant conditions. [flow.rs](../../src/check/flow.rs) separately tracks tag and payload intervals, including known constant arithmetic outcomes. It never assumes a successful lookup on an uncertain index.

**Internal calling convention.** The low 32 bits hold the payload. Bit 32 holds the tag. All higher bits are zero. The standard error codes are 1 for Overflow, 2 for Arithmetic, 3 for Bounds, 4 for AllocError and 5 for IoError. A widened error preserves this code. Absence uses a zero payload. The direct backend reserves two adjacent four-byte slots and passes the pair in one 64-bit register. C11 uses `unsigned long long` in definitions, prototypes and calls. These details are private to the compiler.

**Machine safety.** Direct addition, subtraction and multiplication branch on the signed overflow flag. C11 computes in signed 64-bit arithmetic before narrowing. Both paths guard division and remainder against zero and the minimum integer paired with −1. For `get`, x86-64 uses an unsigned bounds comparison to reject negative indices too. C11 selects the read only in the valid branch. [Native fixtures](../../tests/native/tagged.rs) run the same boundary cases through both backends.

## 🧠 Ownership and allocation

The [memory implementation guide](ownership.md) describes borrowed signatures, move checking, inferred loan lifetimes, explicit allocator limits, cleanup edges and Linux runtime helpers. Start with [ownership.spy](../../examples/ownership.spy) and [borrow.spy](../../examples/borrow.spy).

## Compatibility and limits

Use four spaces and ASCII identifiers. Functions accept six register words. Each descriptor uses two. Integer literals support decimal, binary and hexadecimal. Excessive nesting and expression chains are rejected. The Python reference covers the original P0 fixtures. Rust infers loan lifetimes and reserves the built-in names described in the [changelog](../../CHANGELOG.md).

See [standard library internals](standard-library.md) for string storage, scalar code generation, Linux I/O and extended specializations.

The [regions and effects walkthrough](regions-and-effects.md) covers local arenas, custom placement and `spy explain`. The [data and modules guide](data-and-modules.md) describes multi-origin returns, user enums and scalar generic specialization. General allocator hooks, LLVM and CUDA remain planned. Interval checks establish specific safety properties. They do not prove termination or algorithm correctness.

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
