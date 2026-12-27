# ⚙️ Scalar lowering, static text and Linux runtime

The [user guide](../user/standard-library.md) documents the current surface. This note covers the implementation and its trust boundaries.

```mermaid
flowchart TD
    A[UTF-8 source snapshot] --> B[Lex and decode literals]
    B --> C[Resolve standard imports and data layouts]
    C --> D[Check calls, loans, ranges and effects]
    D --> E[Explain checked operations]
    D --> F[Direct x86-64]
    D --> G[Freestanding C11]
    F --> H[Link requested runtime objects]
    G --> H
    H --> I[Static Linux executable]
```

## Numeric evidence

[Literal inference](../../src/check/lower/numbers.rs) inspects the type of a sibling expression without evaluating it. Lowering evaluates operands once in source order. Integers use [declared limits](../../src/numeric.rs). A signed literal is checked after applying its sign. Analysis uses signed 128-bit endpoints for the full `u64` domain. Multiplication saturates only in the analyzer when the mathematical product exceeds that internal range. Such an endpoint is outside every supported integer domain and fails the proof. This does not introduce saturating arithmetic in the program.

The original `i32` ABI remains unchanged. New scalar values occupy one 64-bit transport word. Narrow signed values are sign-extended. Nonnegative values use zero extension. Generated C performs checked integer operations on unsigned bit patterns and biases the sign bit for signed ordering. Direct code uses signed or unsigned condition codes. The compiler rejects out-of-range source arithmetic before emission.

[Numeric backends](../../src/emit/numeric.rs) pass floating-point bit patterns through integer registers. The direct emitter uses scalar SSE instructions. Unordered comparison flags make only `!=` true for NaN. C11 uses a union at the bit boundary and disables implicit contraction. Interval analysis avoids using float comparisons as integer evidence.

## Text and effects

[Lexing](../../src/lexer.rs) recognizes comments outside strings. [Escape decoding](../../src/parser/literals.rs) validates Unicode scalars. Both emitters write numeric bytes into constant storage. A private string descriptor consists of a pointer and `i32` length in two ABI words. A trailing zero simplifies storage of empty literals. It is outside the logical length.

[Text helpers](../../src/runtime/text.c) rely on the invariant that a `str` always starts as a valid literal. Slice creation checks signed bounds before probing continuation bytes. The endpoint equal to length needs no load. A negative length signals failure privately. [Slice lowering](../../src/check/lower/fallible.rs) requires a checked branch before user code gets the descriptor. The failed `try` edge executes previously registered cleanup. Raw I/O bytes cannot acquire the string type.

[Library signatures](../../src/library.rs) centralize public symbols, parameter types, results and effects. The module loader resolves `std` without probing the project filesystem. These calls are trusted leaves in the call graph. Ordinary argument checking, loan analysis, result obligations and transitive effect checks still apply. The compiler invalidates range facts after an exclusive input operation. A deferred call with a published `block` effect fails.

## Linux runtime and build cache

The [build driver](../../src/build.rs) compiles referenced helper groups into separate cached objects. Direct user functions still use assembly. Calling standard helpers also requires GCC on x86-64. Zig CC builds optimized AArch64 objects. Static linking uses no libc. The [Linux wrappers](../../src/runtime/io.c) implement the target syscall conventions for read, write, openat and close. The trusted native surface includes this C code, the assembler, the C compiler and the kernel.

- A transfer returns the usual packed `Result[i32, IoError]`. A successful short count is observable. Errors, including close failures, use category 5. Linux signals and external termination remain outside this contract.
- File operations use a bounded NUL-terminated path copy. Byte transfers use bounded stack scratch space. Individual temporary arrays use at most 4 KiB each. The functions make no SPython heap request. Kernel resource consumption and total native stack use remain outside `--deny-alloc`.
- The runtime never interprets a SPython string as shell input or a format string. File creation requests exclusive creation. Generated programs run with the launching user’s permissions.

## Layouts and specialization

[Layout checking](../../src/parser/layout.rs) resolves nominal IDs registered before parsing fields. It rejects cycles, private types inside public layouts, embedded owners and inline values wider than four cells. Records sum field widths. Enums reserve a tag and their largest payload. Lowering splits and repacks nested cells through existing projection instructions. A whole-subrecord assignment computes the right side before stores.

The parser still builds the two or four base scalar combinations. A single bare generic parameter also gets candidate signatures and parsed bodies for wider numbers and strings. The [analysis worklist](../../src/check.rs) lowers and emits additional candidates reached by checked calls, including calls inside other specializations. Parsing these candidates still has a cost. The compiler retains the six-register-word limit and rejects recursive calls.

## Regression checks

```bash
cargo test --locked --test native standard::
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
python3 tests/parity.py target/release/spy
```

[CLI tests](../../tests/native/standard.rs) use temporary working directories, byte-exact stdout comparisons and both native paths. They cover malformed literals, invalid character boundaries, numeric overflow, NaN ordering, layout cycles, specializations, aliasing, short transfers, missing files and refusal to overwrite. [Diagnostic rendering](../../src/diagnostic.rs) reads the analyzed snapshot and preserves the default P0 JSON schema.
