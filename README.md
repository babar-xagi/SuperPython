# SuperPython

**Simple, Safe, Static, Super.** 🐍

SuperPython is the home of **SPython**, a statically typed language with indentation-based syntax and native Linux output. The 0.1 preview compiles a small set of integer and boolean programs. Its compiler uses Python. The resulting executables run without a Python interpreter.

[Get started](doc/user/README.md) · [Examples](examples/README.md) · [Compiler guide](doc/developer/README.md) · [Specification](doc/specification.md) · [Roadmap](ROADMAP.md)

## ⚡ Run a program

On x86-64 Linux or Ubuntu under WSL, install Python 3.10+ and GNU binutils. The direct backend needs no Python packages.

```bash
git clone https://github.com/babar-xagi/SuperPython.git
cd SuperPython
python3 spc.py check examples/answer.spy
python3 spc.py build examples/answer.spy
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
| `i32`, `bool`, immutable locals, calls, terminal branches | Arrays, loops, records, generics and typed errors |
| Integer range contracts and overflow checks | Ownership, explicit allocators and effect checking |
| Direct x86-64 assembly, optimized C11 and AArch64 cross-builds | Rust compiler, LLVM and device kernels |
| Per-function object cache and JSON diagnostics | Incremental analysis, proof replay and behavior reports |

The [language specification](doc/specification.md) describes both the preview and the planned language. This is experimental software. Use trusted source files, local toolchains and private build directories.

## 🛠️ Explore the repository

| Directory | Start here |
|---|---|
| [compiler/](compiler/) | Python frontend, interval arithmetic, code emitters and build driver |
| [doc/user/](doc/user/README.md) | Installation, syntax, CLI commands and common errors |
| [doc/developer/](doc/developer/README.md) | Architecture, IR, tests and development workflow |
| [examples/](examples/README.md) | Three runnable programs and one intentional error |
| [tests/](tests/) | Analysis, CLI, native execution and cross-build checks |
| [benchmarks/](benchmarks/README.md) | Reproducible compiler latency measurements |

Run `python3 -m unittest discover -s tests -v` with GCC and binutils available. The AArch64 test also needs Zig. See [Contributing](CONTRIBUTING.md), the [changelog](CHANGELOG.md) and the [Apache 2.0 license](LICENSE).
