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

## 🧭 Project status

| Works in the preview | Planned for later editions |
|---|---|
| `i32`, `bool`, `let`, `var`, calls, branches and loops | Records and generics |
| `Result`, `Option`, `try`, exhaustive `match`, checked arithmetic and `get` | User-defined enums and nested payloads |
| Local arrays, shared views, exclusive edits and checked indexing | Multiple return origins and disjoint mutable splits |
| Buffer moves, inferred loan lifetimes, explicit Linux allocation and `defer` | Arenas and custom allocators |
| Integer contracts and overflow checks | Effect checking |
| Direct x86-64 assembly, optimized C11 and AArch64 cross-builds | LLVM and device kernels |
| Per-function object cache and JSON diagnostics | Incremental analysis, proof replay and behavior reports |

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
