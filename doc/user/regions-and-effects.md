# 🧭 Arenas, effects and allocation reports

An arena lets several temporary buffers share one block of storage. Use one when the buffers have a common point at which their space can be reused. If each buffer needs to escape independently, use [ordinary system buffers](ownership.md).

Build the Rust compiler from the repository root with `cargo build --release --locked`. The examples below use `spy=./target/release/spy`. The Python reference supports P0 only.

## 🧱 Choose the backing storage

| Constructor | Storage | What happens at `release(move pool)` |
|---|---|---|
| `arena(edit(storage))` | An exclusive loan of a mutable inline `i32` array | The original array becomes accessible again |
| `arena(edit(storage, 1, 3))` | Elements 1 and 2 of the array | The loan ends. The checker conservatively protects the entire array until then |
| `arena(move backing)` | A system `Buffer[i32]` that you already own | The arena releases the original mapping |

The constructor creates a local `let` binding with an optional `: Arena` annotation. It acquires no new storage. A moved buffer becomes unavailable immediately. Here is the complete [inline example](../../examples/inline_arena.spy).

```spy
# The arena borrows caller-provided storage. No OS mapping is needed.
def main() -> i32 effects(alloc, free):
    var storage = [7, 7, 7, 7]
    let pool = arena(edit(storage))
    match buffer_zeroed(pool, 2):
        case ok(chunk):
            var data = move chunk
            data[0] = 42
            release(move data)
            release(move pool)
            return storage[0]
        case err(_):
            release(move pool)
            return 1
```

```bash
spy=./target/release/spy
"$spy" build examples/inline_arena.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

The successful request zeroes the first two elements. Moving `chunk` to `var data` permits writing the first element. Releasing both owners gives the caller access to the result. No OS mapping is needed.

## ♻️ Reuse a generation

[arena.spy](../../examples/arena.spy) uses one system allocation for two successive buffers. All sizes and offsets are counts of `i32` elements.

```spy
def work(a: Allocator) -> Result[i32, AllocError] effects(alloc, free):
    let backing = try buffer_zeroed(a, 4)
    let pool: Arena = arena(move backing)
    defer release(move pool)
    var first = try buffer_zeroed(pool, 4)
    first[0] = 99
    release(move first)
    reset(pool)
    let second = try buffer_zeroed(pool, 4)
    defer release(move second)
    if second[0] == 0:
        return ok(42)
    return ok(0)
```

1. `arena_capacity(pool)` is four. `arena_used(pool)` starts at zero and reaches four after the first request.
2. `release(move first)` ends the child’s lifetime. Its space still counts as used. Removing `reset(pool)` makes the second allocation fail, and `main` returns 1.
3. `reset(pool)` sets the cursor to zero. The next successful `buffer_zeroed` clears the requested elements, including the old 99. Reset itself does not erase data.
4. On success, cleanup runs in reverse registration order. The second child goes first, then the pool. A failed `try` runs only the cleanups already registered.

A live child prevents reset and pool release. Moving the child preserves the dependency. Even a zero-length buffer needs release. A view used after its owner’s release makes that release invalid. `defer release(move first)` leaves the owner live until scope exit, so it cannot replace the immediate release before reset. For loop reuse, register `defer reset(pool)` first in the iteration and defer child releases afterwards.

Children can be borrowed by functions through `view` and `edit`. The preview keeps arenas and their child owners local. It rejects returning a child, moving it into another function, or using it to back another arena.

## 🛠️ Supply a custom placement policy

[custom.spy](../../examples/custom.spy) reserves the first element and declines requests larger than three.

```spy
def place(used: i32, capacity: i32, count: i32) -> i32 effects():
    if count > 3:
        return -1
    if used == 0:
        return 1
    return used
```

Use `let pool = custom_allocator(move storage, place)` or `custom_allocator(edit(storage), place)`. The policy takes three unrestricted `i32` inputs in the order shown and returns an element offset. Its published effect set must be empty. It receives no pointer. This interface supports padding, alignment in elements and request limits within a fixed block. It has no arbitrary OS allocation or free hooks.

The compiler emits a policy call for each request. A valid placement satisfies `0 <= count`, `used <= start <= capacity` and `count <= capacity - start`. A negative offset, overlap with previously reserved space or insufficient room yields `AllocError` without changing the cursor or touching any child. Success advances the cursor to `start + count` including any padding. In the example, requesting three elements from offset one leaves four used.

## 🛡️ Make effects visible

| Signature | What callers may assume |
|---|---|
| `def f() -> i32:` | The compiler infers a private bound, including helpers and deferred calls |
| `def f() -> i32 effects():` | No tracked effects are allowed, even through a helper |
| `pub def f() -> i32 effects(alloc, free):` | Public definitions require a written upper bound. Callers account for both effects even if the body uses fewer |

- `alloc` covers any `buffer_zeroed` request, including failed, empty and inline arena requests. Ordinary inline arrays, borrowing, moving and constructing allocator handles do not trigger it.
- `free` covers releasing a buffer or pool and resetting a pool. A child release counts even when the system mapping stays live.
- The [standard I/O modules](standard-library.md) require `io` and `block`. Potentially blocking calls are rejected in deferred cleanup. `spawn`, `suspend`, `foreign` and `device` propagate as declared bounds while their runtime APIs remain planned. An empty bound still permits mutation through an explicit edit and does not guarantee termination.

## 🔎 Trace an unexpected allocation

```bash
"$spy" explain examples/arena.spy --function main
"$spy" explain examples/arena.spy --function work --json
"$spy" check examples/answer.spy --deny-alloc
# Both commands below intentionally fail.
"$spy" check examples/hidden.spy
"$spy" build examples/inline_arena.spy --deny-alloc
```

[hidden.spy](../../examples/hidden.spy) promises `effects()` in `main` and calls an allocating helper on line 8. The diagnostic includes `main -> helper -> buffer_zeroed`. To preserve the promise, arrange for the computation to use an existing view. If allocation is intended, declare the actual bound and handle failure.

`--deny-alloc` checks the effects required by `main` before code generation. A conservative `alloc` declaration on a called helper also triggers it. Uncalled helpers do not contribute. This checks SPython operations and call contracts. Stack use, compiler memory consumption and OS behavior are outside its scope.

`explain` checks the whole file without running or linking it. `--function` selects the output. Invalid files produce the usual diagnostic. In a successful report, read the allocation path, then look for the source line and any `[defer]` marker. Static evidence describes compiler checks. Runtime evidence identifies decisions such as capacity and checked arithmetic. Payload sizes exclude page rounding and bookkeeping. The [compiler guide](../developer/regions-and-effects.md) explains the JSON fields and trust assumptions.
