# 🧠 Ownership, borrowing and cleanup

The Rust preview checks who owns a buffer, which readers or writers can still use it and which exit will release it. Use `spy ir` to inspect those decisions. The Python P0 reference does not implement this milestone.

## Run an owned buffer

[ownership.spy](../../examples/ownership.spy) allocates two zeroed integers, writes both and returns their checked sum.

```python
def work(a: Allocator, x: i32) -> Result[i32, Error]:
    var data: Buffer[i32] = try buffer_zeroed(a, 2)
    defer release(move data)
    data[0] = x
    data[1] = 2
    let items = view(data)
    return ok(try checked_add(items[0], items[1]))

def main() -> i32:
    let allocator = system_allocator(16)
    match work(allocator, 40):
        case ok(value):
            return value
        case err(problem):
            if problem == AllocError:
                return 1
            return 2
```

```bash
cargo build --release --locked
SPY=./target/release/spy
"$SPY" check examples/ownership.spy
"$SPY" ir examples/ownership.spy --json
"$SPY" build examples/ownership.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

| Change in a copy | Outcome | Cleanup in `work` |
|---|---|---|
| Leave the example as written | Returns 42 | Releases the buffer once after computing the answer |
| Use `system_allocator(1)` | The request exceeds the limit. Main returns 1 | No buffer was created |
| Pass `2147483647` instead of 40 | Addition overflows. Main returns 2 | The failed `try` releases the buffer before returning |

## 📦 Allocation and transfer

`system_allocator()` constructs an allocator value. The optional argument limits the number of **elements per request**. For example, `system_allocator(16)` accepts up to 16 integers per allocation. The limit is independent of other live allocations. Creating the allocator does not acquire storage.

`buffer_zeroed(a, n)` requests `n` zeroed `i32` elements. Use `try` in a binding inside a function returning a compatible `Result`, or match the allocation directly. The compiler specializes these two forms for a linear success payload. It cannot yet store a general `Result[Buffer[i32], AllocError]` in a variable.

```python
def main() -> i32:
    let a = system_allocator()
    match buffer_zeroed(a, 1):
        case ok(data):
            var owned = move data
            owned[0] = 42
            let answer = owned[0]
            release(move owned)
            return answer
        case err(_):
            return 1
```

- A negative count, a negative allocator limit, an over-limit request or an OS allocation failure produces `AllocError`. A valid empty request uses no mapping and still creates an owner.
- A successful binding owns the storage. `var` permits writes. `let` owners can be moved or released. Owner parameters are immutable. To write through one, transfer it to a mutable binding.
- Transfer a named buffer with `move b` in a binding, argument or return. The original binding becomes unavailable. Every structural path must release or transfer its owner. A move on just one branch prevents later unconditional use.
- `release(move b)` consumes the owner immediately. `defer release(move b)` reserves it for cleanup. You can still read, write and borrow it until cleanup, but cannot move it away or register it twice.

Check [moved.spy](../../examples/moved.spy) for an intentional line 8 error. The old name cannot read the length after the transfer.

## 🔐 Inferred lifetimes

The compiler follows uses through branches and loop back edges. A loan can end before its block closes. No lifetime annotations are needed for the supported cases.

```python
def main() -> i32:
    var x = 2
    let reader: ref[i32] = ref(x)
    let before = read(reader)
    let writer: mutref[i32] = mutref(x)
    write(writer, 40)
    return x + before
```

The final `read(reader)` finishes before the writer is created. Moving that read after `write` would keep a shared loan live across the write. `read` takes a scalar snapshot. `write` requires exclusive access. Local scalar references support `i32` and `bool`.

Use `view(a)` to share a sequence and `edit(a)` for exclusive access. The compiler conservatively treats the entire backing allocation as overlapping. A shorter reborrow may use an edit, and the parent can resume after the child’s last use. Copying a shared view retains its original storage dependency.

[borrow.spy](../../examples/borrow.spy) passes views and edits to functions. The compiler infers a sole borrowed input. For multiple inputs, specify [permitted origins](data-and-modules.md) with `borrows(...)`. The caller keeps the original storage live for as long as the returned view is used. Returning a loan into a stack array or a consumed owner is rejected.

## 🧹 Scope cleanup

`defer` registers a direct call for the current block. Use `release(move b)`, `write(reference, value)` or a function returning `unit`. Arguments must be named locals or explicit moves of owners. Names are resolved at registration. The cleanup reads the final values on exit. Calls run in reverse registration order, from inner blocks outward.

| Exit | Actions that run |
|---|---|
| Normal completion | Current block |
| `break` or `continue` | Blocks exited through the current iteration |
| `return` or failed `try` | All active blocks in the function, after the outgoing value is prepared |
| Failure before a registration | Only actions registered earlier |

A `unit` function may fall through or use a bare `return`. Deferred arguments count as future uses for borrowing. Cleanup cannot be guaranteed after a process kill, an OS fault or stack exhaustion.

## Preview boundaries

The current allocator targets 64-bit Linux. The host can overcommit memory, so a successful request cannot guarantee every later page fault will succeed. Buffers hold `i32` elements and have fixed length. Use [`get`](typed-errors.md) for uncertain reads. Direct indexing still needs a proof.

Scalar references stay local. Function signatures can use `view[T]`, `edit[T]` and `Buffer[i32]`, with a six-register-word limit. Each sequence takes two words. Shared view returns support one inferred origin. See [regions and effects](regions-and-effects.md) for arenas, custom placement and effect declarations. The [data guide](data-and-modules.md) covers explicit origins and local owning structs. Returning edits and owner reassignment remain planned.

[User guide](README.md) · [Compiler design](../developer/ownership.md) · [Tests](../../tests/native/memory.rs)
