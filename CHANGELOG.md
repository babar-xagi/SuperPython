# 📝 Changelog

## Rust milestone 10 · Incremental compilation

- Added [`spy graph` and incremental checks](doc/user/incremental.md) with import, concrete call, reverse and allocator policy edges.
- Cached checked units by resolved definition and consumed interfaces. Revalidated transitive effects, ownership dependencies and allocation policy on edits.
- Added bounded parallel native compilation, object integrity checks, toolchain tracking and link reuse. Added `--no-incremental` and `--jobs`.
- Added [regression tests](tests/native/incremental.rs), [compiler notes](doc/developer/incremental.md) and [paired measurements](benchmarks/README.md) including slower private edits on two workloads.

## Rust milestone 9 · Generic collections, transfers and allocator integration

- Added [generic collections](doc/user/generic-collections.md) over `bool`, `i8`, `u8`, `i16`, `u16`, `i32` and `u32`. The original constructor defaults remain valid. Added matching scalar success payloads and typed iteration.
- Implemented move-only collection and file parameters, returns and concrete fallible owner factories. `Reader` and `Writer` are reserved mode-specific types. The checker rejects stranded arguments, consumed receivers and region escapes.
- Integrated vectors, strings and maps with arenas and custom placement. Added bounded clear, reverse, removal, membership, prefix tests and map value iteration.
- Added [implementation notes](doc/developer/generic-collections.md), [CLI tests](tests/native/generic_collections.rs), region rollback checks in the C harness and three runnable examples.

## Rust milestone 8 · Collections, iterators and file handles

- Added [`Vec[i32]`, `String` and `HashMap[i32, i32]`](doc/user/collections.md) with explicit allocator limits, fallible growth, bounded mutations and shared iteration. `Vec`, `String`, `HashMap` and `File` are now reserved binding names.
- Extended last-use checking to vector views. Mutation and movement of an active iterator source are rejected. Loop widening preserves the guarded counter threshold through nested loops.
- Added mode-checked persistent Linux files, dynamic text writes, mandatory checked close and allocation paths for standard calls in `spy explain`. Explicit `err` accepts standard categories in an `Error` context.
- Added [implementation notes](doc/developer/collections.md), [native regression tests](tests/native/collections.rs) and an [allocator failure and map harness](tests/runtime/collections.c).

## Rust milestone 7 · Text, numeric types and standard modules

- Added static UTF-8 `str`, checked slicing, byte lookup and equality. The Rust compiler now reserves `str`, the additional primitive names and `IoError`.
- Added fixed-width and pointer-width integer domains, `f32` and `f64`, nested inline layouts, tagged generic signatures and additional scalar specializations.
- Added `std.text`, `std.io` and `std.fs`. Linux console and file transfers return byte counts or `IoError`. The compiler checks `io` and `block` and rejects potentially blocking deferred cleanup. Direct builds using these helpers require GCC.
- Added source context to human diagnostics, opt-in `--json --context` and standard call evidence to `spy explain`. See the [user guide](doc/user/standard-library.md), [compiler notes](doc/developer/standard-library.md) and [integration tests](tests/native/standard.rs).

## Rust milestone 6 · Data, modules and extended ownership

- Added local module imports, aliases, public interfaces, `--source-dir` and file-aware diagnostics. `spy explain` reports qualified names, concrete generic instances and returned view origins. Revisions include imported files.
- Added inline structs with checked field mutation, enums with exhaustive matching and generic functions and data types over `i32` and `bool`. The Rust preview checks all supported specializations and rejects local bindings that shadow visible declarations.
- Added local structs with linear buffer fields, partial moves and explicit `borrows(...)` for shared view returns. Read the [user guide](doc/user/data-and-modules.md), [compiler notes](doc/developer/data-and-modules.md) and [tests](tests/native/data.rs). The Python reference remains at P0.

## Rust milestone 5 · Regions and effects

- Added local arenas backed by moved buffers or borrowed arrays, checked custom placement, explicit reset and generation checks on both native backends.
- Added `pub def` with mandatory effect bounds and private effect inference, including deferred calls. The Rust compiler reserves `Arena` as a type and the new allocator operations as function names.
- Added `spy explain` with source evidence, `--function` and JSON, plus `--deny-alloc` for entry-point checks. See the [user guide](doc/user/regions-and-effects.md), [implementation](doc/developer/regions-and-effects.md) and [tests](tests/native/regions.rs). The Python reference remains at P0.

## Rust preview · Ownership and cleanup

- Added linear `Buffer[i32]` owners, `move`, explicit `release`, `system_allocator` and fallible `buffer_zeroed`. Direct x86-64 and optimized C11 builds share Linux allocation helpers.
- Added local `ref` and `mutref`, borrowed function arguments, shared view returns from one inferred input and shorter reborrows. Loans now end at their last possible use. A write after a reader's final use may compile where the earlier block-based rule rejected it.
- Added `unit` calls and `defer` for cleanup on normal block completion, return, failed `try`, break and continue. The JSON IR exposes lifetime events and releases.
- Added [user examples](doc/user/ownership.md), [compiler notes](doc/developer/ownership.md) and [regression tests](tests/native/memory.rs). The Python reference remains at P0.

## Rust preview · Typed errors and safe access

- Added `Option[T]`, `Result[T, E]`, constructors, exhaustive `match` statements and explicit `try` propagation. The compiler checks pending results across branches, overwrites and early exits.
- Added `get` for optional indexed reads and checked addition, subtraction, multiplication, division and remainder. See the [user guide](doc/user/typed-errors.md).
- Extended both native backends and the JSON IR. Tagged functions use a private packed representation. The Python reference remains at P0.
- Reserved `Result`, `Option` and the supported standard error type names. Constructor and checked operation names remain available as local names. They cannot be redefined as functions.

## Rust preview · Arrays and checked control flow

- Added `let` and `var`, assignment, `if/elif/else`, range `for`, `while`, `break`, `continue` and `pass`.
- Added fixed local arrays, bounds-checked indexing, `len`, shared views and exclusive edits with block-scoped loans.
- Added interval analysis across branches, loop iterations and array writes. Both native emitters use the same checked instructions.
- Added [runnable examples and diagnostics](doc/user/arrays-and-loops.md). The Rust compiler now reserves `Array`, `len`, `view`, `edit` and `slice` as binding names. The Python reference remains at P0.

## Rust P0 milestone

- Added the `spy` CLI with independent Rust tokenization, parsing, range checking and code emission.
- Added native x86-64 builds, optimized C11, Linux AArch64 cross-builds and per-function object reuse to the Rust driver.
- Added Rust CLI tests and comparisons with the Python reference for valid and invalid programs.
- Extended the latency benchmark with `--spy` to measure a prebuilt compiler.

## 0.1 preview

Initial repository preview of the SPython scalar compiler.

### Language

- Lowercase `.spy` sources, typed functions, immutable locals and returning branches.
- Signed 32-bit arithmetic, booleans and integer comparisons.
- Range contracts with call-site, return and overflow diagnostics.

### Tooling

- Check, IR, assembly, C and native build commands with JSON output.
- Direct x86-64 assembly and optimized C11 generation with Linux AArch64 cross-compilation through Zig CC.
- Per-function object caching and a benchmark for fresh, unchanged and edited builds.

### Documentation and tests

- User and developer guides, runnable examples and one intentional overflow error.
- Edition 1 design specification and conformance requirements for future profiles.
- Automated checks for analysis, native execution, object reuse and AArch64 ELF identification.

See the [roadmap](ROADMAP.md) for work beyond this preview.
