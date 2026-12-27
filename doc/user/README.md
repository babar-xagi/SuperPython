# 📖 SPython user guide

See [incremental builds](incremental.md) to trace dependencies, understand reuse and force a fresh compile.

The Rust compiler supports [arrays, slices, mutation and loops](arrays-and-loops.md) and [typed errors and safe lookups](typed-errors.md) in addition to the scalar programs shared with the Python reference. Run all commands from the repository root. Examples use a Linux shell, including WSL Ubuntu.

## 1. Check your tools

| What you want to do | What you need |
|---|---|
| Build the Rust compiler | Current stable Rust and Cargo, plus a native linker |
| Run the alternative Python compiler | Python 3.10 or later and its standard library |
| Build and run a native program | Linux x86-64, GNU assembler and linker |
| Use standard library modules on x86-64 | GCC and GNU binutils, including direct builds |
| Optimize a native program | GCC plus GNU binutils |
| Build an AArch64 Linux executable | Zig with `zig cc` on PATH. Tested with Zig 0.17.1 |

On Ubuntu, these commands install native tools and the optional Python reference prerequisites. Install a current stable Rust toolchain separately for Cargo.

```bash
sudo apt update
sudo apt install python3 binutils gcc
python3 --version
uname -m
```

## 2. Write a program

Save this as `first.spy`. Use four spaces for indentation and the lowercase file extension.

```python
def main() -> i32:
    answer: i32 = 6 * 7
    return answer
```

```bash
cargo build --release --locked
./target/release/spy check first.spy
./target/release/spy build first.spy --out-dir build/first
status=0
./build/first/x86_64/direct/program || status=$?
echo "$status"
```

Expect `42`. The executable returns a signed integer through the Linux exit syscall. The shell sees its low eight bits. For example, a return value of −1 appears as 255. There is no print function in the preview.

You can substitute `python3 spc.py` for `./target/release/spy` to try the Python reference. See [Rust setup](../developer/rust-compiler.md).

## 3. Read the supported syntax

- Start with a parameterless `def main() -> i32:`. The entry file can import local modules. Other functions accept up to six register words. Each view, edit, buffer, string or copyable data value uses two. Forward calls work. Recursive call cycles are rejected.
- Use `i32` for signed integers from −2,147,483,648 through 2,147,483,647. Use `bool` for `True` and `False`. A condition must be a boolean.
- Use `x: i32 = 4` for a typed immutable local. Rust also supports `let x = 4`, `var x = 4`, fixed arrays, views, `if/elif/else`, `for` and `while`. See the [worked example](arrays-and-loops.md).
- Integer arithmetic supports `+`, `-` and `*`. Comparisons support `<`, `<=`, `>`, `>=`, `==` and `!=`. Both arms of a final `if/else` must return.
- Choose `checked_add`, `checked_sub`, `checked_mul`, `checked_div` or `checked_rem` for fallible arithmetic. Use `get` to read an uncertain index. [Learn how to handle both outcomes](typed-errors.md).
- Initial `requires` and `ensures` clauses compare a parameter or `result` to an integer literal. Each clause narrows the permitted interval. Use ordering comparisons or equality. A hole such as `x != 0` cannot be a range contract.
- Follow [generic collections and ownership transfer](generic-collections.md) for typed containers, region storage and move-only calls.
- Use [collections and file handles](collections.md) for explicit growth, borrowed iteration and checked close.
- See [text, numbers and I/O](standard-library.md) for UTF-8, scalar widths, nested structs and standard modules.
- See [data and modules](data-and-modules.md) for structs, enums, generics, imports, buffer fields and `borrows`.
- See [regions and effects](regions-and-effects.md) for arenas, custom placement, `effects()` and `spy explain`.
- See [ownership and cleanup](ownership.md) for `move`, scalar references, borrowed functions, explicit allocators and `defer`.
- Imports, exceptions and arbitrary Python expressions are outside this preview.

## 4. Fix an overflow diagnostic

```bash
./target/release/spy check examples/overflow.spy --json
```

This command deliberately exits with status 1. The function accepts all signed 32-bit values. An input of 2,147,483,647 makes `x + 1` too large, even though the actual caller supplies 41.

You can require `x <= 2147483646`, which narrows the input domain. Alternatively [guard.spy](../../examples/guard.spy) handles the largest value in a separate branch. The two solutions make different promises to callers.

The checker can also reject mathematically safe code. When it loses the relationship between two expressions, it may be unable to prove their difference fits. Make the bound clear in the source and add a minimal example when reporting such cases.

## 5. Choose the next step

[CLI reference](cli.md) · [Example catalog](../../examples/README.md) · [Design specification](../specification.md) · [Project home](../../README.md)
