# 🔁 Arrays, slices and checked control flow

Use the Rust `spy` compiler for this milestone. The Python reference covers the earlier scalar subset.

## Run a complete example

[window.spy](../../examples/window.spy) doubles the three middle elements of an array, then sums them. The two outer elements stay outside the slice.

```python
def main() -> i32:
    var data: Array[i32, 5] = [99, 4, 7, 10, 99]
    if len(data) >= 4:
        let middle: edit[i32] = edit(data, 1, 4)
        for i in 0..len(middle):
            middle[i] = middle[i] * 2

    let window: view[i32] = data[1:4]
    var total: i32 = 0
    var cursor = 0
    while cursor < len(window):
        total = total + window[cursor]
        cursor = cursor + 1
    return total
```

```bash
cargo build --release --locked
SPY=./target/release/spy
"$SPY" check examples/window.spy
"$SPY" build examples/window.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

The array owns the five elements. The edit borrows positions 1, 2 and 3 through its last use in the loop. The later view reads 8, 14 and 20 from those same positions. Slices do not allocate a second array. Neither backend needs a heap allocator or garbage collector for these operations.

## 🧱 Bindings and storage

| Code | Rule |
|---|---|
| `let limit = 3` or `limit: i32 = 3` | Immutable local. A type annotation constrains the initializer |
| `var count = 0` then `count = count + 1` | Initialize before use. Reassignment preserves the type |
| `let saved = count` | Snapshot the current scalar value. Changing `count` leaves `saved` unchanged |
| `var flags = [False, True]` | Fixed length, uniform `bool` or `i32` elements. Only a mutable owner or exclusive edit permits element writes |
| `let empty: Array[i32, 0] = []` | An empty literal needs an explicit type. Length is zero and no index is valid |
| `let x = flags[0]` | Read one scalar. Indices start at zero and cannot be negative |

All declarations need initializers. Names belong to their block. Redeclaring a visible name is an error. This milestone supports local arrays and slices. Function signatures support scalars, [tagged values](typed-errors.md) and [borrowed views, edits and owners](ownership.md). Whole-array reassignment, resizing, nested arrays and returning a local view are outside this subset.

## ✂️ Borrowing a range

Use a named source and bind the result with `let` or an immutable typed declaration. The interval includes `start` and excludes `end`.

| Expression | Access |
|---|---|
| `view(a)` or `a[:]` | Shared read access to all elements |
| `a[1:4]`, `slice(a, 1, 4)` or `view(a, 1, 4)` | Shared read access to a subrange |
| `a[:2]` or `a[2:]` | Omitted start defaults to zero. Omitted end defaults to `len(a)` |
| `edit(a)` or `edit(a, 1, 4)` | Exclusive read and write access to a mutable array |
| `len(s)` | Element count in this array or slice |

A shared view allows other readers, including subviews. It prevents owner writes. An exclusive edit blocks other access through the owner. Loans cover the entire owner through their last possible use, even for disjoint ranges. An edit may be reborrowed for a shorter lifetime. See [inferred lifetimes](ownership.md). `let w = edit(a)` fixes which storage `w` refers to while allowing `w[0] = 7` when the index is valid.

For an unknown index use [`get(s, i)`](typed-errors.md) to receive an `Option`. For direct access the compiler requires proof of `0 <= start <= end <= len(a)` and `0 <= i < len(s)`. An empty slice at the end is valid. These formulas describe the proof obligations. Write separate comparisons in source. The preview uses `i32` indices and lengths. Edition 1 plans `usize` and a fallible `slice` returning `Result`.

## 🚦 Branches and loops

- `if`, `elif` and `while` require a `bool`. A conditional may omit `else` and execution can continue after it.
- `for i in start..end` evaluates both signed bounds once, left to right. The loop index is immutable. Equal or reversed bounds run zero iterations.
- `while` tests before every iteration. `continue` jumps to that test in a `while` and to the increment in a `for`. `break` exits the nearest loop. `pass` does nothing. See [search.spy](../../examples/search.spy).
- All structural function paths must return a value. A loop alone cannot guarantee a return. Statements after an unconditional transfer in the same block are rejected.

## 🛡️ Diagnose an unsafe access

```bash
./target/release/spy check examples/bounds.spy --json
```

This deliberately fails on line 6. A two-element slice accepts indices 0 and 1. The loop also reaches 2. Replace `0..3` with `0..len(pair)` in a copy to fix it. A longer backing array cannot extend the view.

For a caller-supplied index, guard both ends before reading.

```python
def at(i: i32) -> i32:
    let a = [1, 42]
    if i < 0:
        return 0
    if i >= len(a):
        return 0
    return a[i]
```

The checker reasons about reachable paths, including later iterations and array writes. When it cannot establish safety it rejects the program during checking. Long loops and correlated variables may lose precision. Acceptance does not guarantee termination, enough stack space or the intended answer.

[User guide](README.md) · [Compiler internals](../developer/rust-compiler.md) · [CLI](cli.md)
