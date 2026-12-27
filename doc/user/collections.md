# 🧰 Collections, iterators and file handles

The Rust preview supports `Vec[T]`, an owned UTF-8 `String`, `HashMap[K, V]` and Linux files. These are linear owners. See [generic collections and ownership transfer](generic-collections.md) for supported types, move-only calls, arenas and custom placement. The compiler checks the cleanup path even when a `try` can leave the function early.

## 🚀 Run the examples

On x86-64 Linux or Ubuntu under WSL, install a stable Rust toolchain, GCC and GNU binutils. Run from the repository root.

```bash
cargo build --release --locked
spy=./target/release/spy
"$spy" explain examples/collections.spy --function total
"$spy" build examples/collections.spy --backend direct
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

| Example | What to look for |
|---|---|
| [collections.spy](../../examples/collections.spy) | Grow a vector, insert scores into a map and sum the values using checked addition |
| [string.spy](../../examples/string.spy) | Build a message from two UTF-8 fragments, count newline bytes and write to stdout |
| [handles.spy](../../examples/handles.spy) | Create `pair.txt` exclusively and read it back. Run the binary in a fresh directory. A second run returns 1 and preserves the existing file |

Use `--backend opt` and run `./build/x86_64/opt/program` to exercise the C11 backend. Both backends link the same trusted runtime helpers.

## 🧠 Where storage comes from

```spy
import std.vec

def answer() -> Result[i32, Error] effects(alloc, free):
    let heap = system_allocator(8)
    var values: Vec[i32] = try vec.new(heap, 0)
    defer release(move values)
    let capacity = try vec.reserve(values, 2)
    let count = try vec.push(values, 42)
    let items = vec.view(values)
    match get(items, 0):
        case some(n):
            return ok(n)
        case none():
            return err(Bounds)

def main() -> i32:
    match answer():
        case ok(n):
            return n
        case err(_):
            return 1
```

1. `system_allocator(8)` sets a per-request limit of eight logical elements. Constructing the allocator itself takes no heap storage.
2. With a system allocator, `new(heap, capacity)` allocates a header and, for positive capacity, separate backing storage. The limit applies to logical capacity. Metadata, page rounding and temporary storage during growth are extra. A zero-capacity collection still owns a header.
3. `defer release(move values)` reserves cleanup on all subsequent exits. Reads and writes remain possible. Moving again or explicitly releasing the same owner fails the check.
4. `reserve(owner, minimum)` uses the original allocator. The argument is the desired **total** capacity. A smaller nonnegative request keeps the current capacity. Successful growth preserves entries. On failure the original owner, contents and capacity remain valid.
5. `push`, `append` and `put` never grow automatically. A full collection returns `Bounds` for an insertion that needs extra space. You can handle that case, reserve more and retry.

`new` and `reserve` report `AllocError` for negative sizes, rejected limits, unrepresentable storage sizes or allocation failure. Use `try` in a compatible function or match the constructor directly with `ok(owner)` and `err(problem)`. The success case must bind the owner. Case bindings are immutable. Use `var writable = move owner` to continue with mutation. A constructor result cannot be stored as a general tagged value. Standard errors can be widened to `Error` by `try` or `return err(problem)`.

## 📚 Operations

Import `std.vec`, `std.string` or `std.map`. Lengths, capacities and indices are `i32`. Elements, keys and values use the selected types. Each module provides the following operations.

| Call | Result | Possible effects |
|---|---|---|
| `new(heap, capacity)` | Fresh empty owner or `AllocError` | `alloc` |
| `len(owner)` or the global `len(owner)` | Initialized elements, bytes or live entries | None |
| `capacity(owner)` | Reserved elements, bytes or table slots | None |
| `reserve(owner, minimum)` | `Result[i32, AllocError]` with resulting capacity | `alloc, free` |
| `release(move owner)` | `unit`, also available as a global call | `free` |

Use `var` for mutation. All bounded updates in the table below have empty effect sets. A failed update leaves the collection unchanged.

| Call | Success or absence |
|---|---|
| `vec.push(v, x)` | New length or `Bounds` |
| `vec.set(v, i, x)` | Stored value or `Bounds` outside the initialized prefix |
| `vec.get(v, i)`, `vec.pop(v)` | `Option[T]`. A negative or past-end index and an empty pop return `none()` |
| `vec.view(v)` | Shared `view[T]` of the initialized prefix for `i32` and `bool`. Pass it to existing view functions without copying |
| `string.append(s, text)` | New byte length or `Bounds`. Takes a valid `str` and appends all its bytes or none |
| `string.equal(s, text)` | `bool` comparing exact bytes against a `str` |
| `string.byte_at(s, i)` | `Option[i32]` with a byte from 0 to 255 |
| `map.put(m, key, value)` | Live entry count or `Bounds`. Replacing an existing key works even at capacity |
| `map.get(m, key)`, `map.remove(m, key)` | `Option[V]`. Removal returns the previous value |
| `map.key_at(m, i)` | Key at physical slot `i` or `none()`. Slot order may change during growth |

The owned `String` accepts [static strings and checked slices](standard-library.md). It preserves embedded NUL bytes. Appending `"🐍"` requires four free bytes. Raw file bytes cannot be reinterpreted as text. Use `io.write_string(s)` or `fs.write_string(file, s)` for a single synchronous transfer.

## 🔄 Iteration and borrowing

```spy
for score in vec.items(scores):
    let size = try map.put(counts, score, score)
```

`vec.items(v)` visits values in index order. `string.bytes(s)` visits UTF-8 bytes. `map.keys(m)` visits each live key once in unspecified order and scans the entire capacity. The binding is a copied element, byte, key or [map value](generic-collections.md) of the corresponding type. These adapters are available only after `in`. They support nesting, `break`, `continue` and early return without heap allocation. During the loop you can read the source, including nested iteration. You cannot mutate, move or release it, even immediately before `break`.

A vector view has a different lifetime rule. Its loan ends after its last possible use, including uses through aliases, returned views and subsequent loop iterations. For example, this change to `answer` fails at `reserve`.

```spy
let items = vec.view(values)
let grown = try vec.reserve(values, 4)
return ok(len(items))
```

Read `len(items)` before growing, or take a new view after growth. A live view blocks every vector write, even when the requested capacity already fits.

## 📂 File ownership

```spy
import std.fs

def save(path: str) -> Result[i32, IoError] effects(io, block):
    let file: File = try fs.create_new(path)
    match fs.write(file, "AB"):
        case ok(n):
            let closed = try fs.close(move file)
            return ok(n)
        case err(problem):
            let closed = try fs.close(move file)
            return err(problem)
```

| Operation | Contract |
|---|---|
| `fs.open_read(path)` | Read-only owner or `IoError` |
| `fs.create_new(path)` | Write-only owner or `IoError`. Exclusive creation requests mode `0600` subject to umask |
| `fs.read_into(file, edit(buffer))` | Reads up to 4,096 bytes into `i32` cells. The unread suffix is unchanged |
| `fs.write(file, text)`, `fs.write_string(file, s)` | Write a `str` or an owned `String` without consuming the source |
| `fs.close(move file)` | Consumes the handle even on failure. Returns zero on success |

Each operation declares `io, block`. Transfers and close return `Result[i32, IoError]`. A transfer reports the actual count. Short reads and writes are possible. A zero read can mean EOF or an empty destination. Repeated transfers share the current position, including across moves. [Path rules](standard-library.md) also apply here. A partial write may leave a new file behind.

A bare `try fs.write(file, text)` before closing the handle would leak on the error edge. Match the transfer and close in both branches as shown above. If both operations fail, this example forwards the close error. `defer` requires nonblocking, non-failing cleanup, so `fs.close` must be handled explicitly.

## 🔎 What the preview checks

```bash
"$spy" check examples/handles.spy --deny-alloc
"$spy" check examples/collections.spy --deny-alloc  # expected rejection
"$spy" explain examples/string.spy --function greet --json
```

The allocation policy tracks SPython heap effects. Kernel resources and native stack use are outside that policy. System owners can cross function boundaries with [explicit moves](generic-collections.md). Arena-backed collections stay local. Nested owner payloads, mutable iterators, seeking and automatic I/O retries remain future work.

[Compiler design](../developer/collections.md) · [Ownership](ownership.md) · [Regions and effects](regions-and-effects.md) · [User guide](README.md)
