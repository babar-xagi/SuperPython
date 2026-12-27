# SuperPython

**Simple, Safe, Static, Super.** 🐍

SuperPython is the home of **SPython**, a statically typed language with indentation-based syntax and native Linux output. The Rust `spy` compiler supports [arrays, slices and checked loops](doc/user/arrays-and-loops.md), [typed errors and safe lookups](doc/user/typed-errors.md), and [ownership and cleanup](doc/user/ownership.md). A separate Python implementation serves as the P0 scalar reference. The resulting executables run without a Python interpreter.

[Get started](doc/user/README.md) · [Examples](examples/README.md) · [Compiler guide](doc/developer/README.md) · [Specification](doc/specification.md) · [Roadmap](ROADMAP.md)

## ⚡ Run a program

On x86-64 Linux or Ubuntu under WSL, use a current stable Rust toolchain, Cargo and GNU binutils. See the [Rust guide](doc/developer/rust-compiler.md) for build options.

```bash
git clone https://github.com/babar-xagi/SuperPython.git
cd SuperPython
cargo build --release --locked
./target/release/spy check examples/answer.spy
./target/release/spy build examples/answer.spy
```

The program returns its answer as a Linux exit status. Capture it explicitly so the example also works in shells with `set -e`.

```bash
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

## ⚡ Incremental compilation

Run `./target/release/spy build examples/answer.spy --json` twice. On the second build, look for `"exact":true` and `"linked":false`. Use `spy graph` to inspect dependencies and `spy check --incremental` to reuse successful function checks. See the [edit walkthrough](doc/user/incremental.md) and [timings for 2 and 100 modules](benchmarks/README.md).

## 🔎 What the compiler checks

```python
def double(x: i32) -> i32:
    requires(x >= 0)
    requires(x <= 100)
    ensures(result >= 0)
    ensures(result <= 200)
    return x * 2
```

The compiler checks the body for every input from 0 to 100 using integer bounds. Try changing the call in [answer.spy](examples/answer.spy) to `double(101)`. The caller now violates the contract. Changing the body to `return 0` still satisfies both output bounds, so a separate execution test checks the intended answer.

## 🐍 Print UTF-8 text

With GCC installed, build the [hello example](examples/hello.spy) and capture its exit status.

```bash
./target/release/spy build examples/hello.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

The program prints `🐍 SPython #7`. The [standard library guide](doc/user/standard-library.md) covers text slicing, console and file I/O, numeric types and nested values.

## 🧰 Grow collections explicitly

The [collections guide](doc/user/collections.md) introduces `Vec[T]`, owned UTF-8 `String`, `HashMap[K, V]`, shared iteration and Linux files. The [transfer guide](doc/user/generic-collections.md) shows generic functions, ownership across modules and region-backed growth. The [scores example](examples/collections.spy) reserves space before pushing a second element. Inspect its effects and cleanup paths with GCC installed for native builds.

```bash
./target/release/spy explain examples/collections.spy --function total
./target/release/spy build examples/collections.spy --backend opt
./target/release/spy check examples/handles.spy --deny-alloc
./target/release/spy explain examples/region_collections.spy --function work
./target/release/spy build examples/generic_collections.spy
```

## 🧱 Build a multi-file program

```bash
./target/release/spy build examples/modules/main.spy
./target/release/spy explain examples/modules/main.spy --function lib.readings.select
```

The [entry module](examples/modules/main.spy) uses a [library](examples/modules/lib/readings.spy) with a struct, a three-variant enum and a generic function. The program returns 42. The [data and modules guide](doc/user/data-and-modules.md) also covers moving buffer fields and returning views with explicit origins.

## 🧠 Inspect allocations and cleanup

```bash
./target/release/spy explain examples/arena.spy --function main
./target/release/spy explain examples/custom.spy --function work --json
./target/release/spy check examples/answer.spy --deny-alloc
```

The first command traces `main -> work -> buffer_zeroed`. Compare [an inline arena](examples/inline_arena.spy) with [a rejected hidden allocation](examples/hidden.spy). The [regions and effects guide](doc/user/regions-and-effects.md) explains how to reuse storage and read the report.

## 🧭 Project status

| Works in the preview | Planned for later editions |
|---|---|
| Signed and unsigned integers, `f32`, `f64`, `bool`, calls, branches and loops | Explicit conversions and wider container elements |
| Static and growable UTF-8 strings, checked slicing and Linux file handles | Validation of arbitrary byte inputs and file seeking |
| Generic vectors and maps over seven scalar types, owner transfers and regional growth | Aggregate elements and mutable iterators |
| Local imports, public interfaces, nested values and scalar generic specialization | Package distribution and broader generic bounds |
| `Result`, `Option`, `try`, exhaustive `match`, checked arithmetic and `get` | Nested payloads |
| Local arrays, shared views, exclusive edits and checked indexing | Disjoint mutable splits |
| Buffer moves, local owning structs, multiple return origins, Linux allocation and `defer` | Passing owning structs by value and owner reassignment |
| Local arenas, custom placement, generation checks, effect inference and `spy explain` | General allocator hooks and cross-function regions |
| Integer contracts and overflow checks | Optional formal proofs |
| Direct x86-64 assembly, optimized C11 and AArch64 cross-builds | LLVM and device kernels |
| Semantic reuse, dependency graphs and parallel object builds | Incremental parsing and proof replay |

The [language specification](doc/specification.md) describes both the preview and the planned language. This is experimental software. Use trusted source files, local toolchains and private build directories.

## 🛠️ Explore the repository

| Directory | Start here |
|---|---|
| [src/](src/) | Rust lexer, parser, range checks, native code generation and build driver |
| [compiler/](compiler/) | Python frontend, interval arithmetic, code emitters and build driver |
| [doc/user/](doc/user/README.md) | Installation, syntax, CLI commands and common errors |
| [doc/developer/](doc/developer/README.md) | Architecture, IR, tests and development workflow |
| [examples/](examples/README.md) | Runnable programs and intentional safety errors |
| [tests/](tests/) | Analysis, CLI, native execution and cross-build checks |
| [benchmarks/](benchmarks/README.md) | Reproducible compiler latency measurements |

Run `cargo test --locked` for Rust. To test the Python reference, run `python3 -m unittest discover -s tests -v` with GCC and binutils available. The AArch64 test also needs Zig. See [Contributing](CONTRIBUTING.md), the [changelog](CHANGELOG.md) and the [Apache 2.0 license](LICENSE).
