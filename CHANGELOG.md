# 📝 Changelog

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
