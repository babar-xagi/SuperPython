# ⚙️ Linear resources and native collections

[User operations](../user/collections.md) share one ownership analysis with buffers. The trusted surface includes the compiler, freestanding C and assembly helpers, native toolchain and Linux kernel. The checker establishes source-level lifetime and effect rules. Tests exercise the runtime separately.

## 🔀 From source to a live owner

```mermaid
flowchart TD
    A[Resolve standard import] --> B[Check arguments and effects]
    B --> C[Call native constructor]
    C --> D{Nonzero handle?}
    D -->|No| E[Error case or cleanup and return]
    D -->|Yes| F[Open linear place]
    F --> G[Read or exclusive operation]
    G --> G
    G --> H{Consume owner}
    H -->|Move| F
    H -->|Collection| I[Release storage]
    H -->|File| J[Close once and handle Result]
```

[Standard signatures](../../src/library.rs) declare private `Type::Handle(Resource)` transport types. The parser accepts concrete owner parameters and returns as described in [transfer lowering](generic-collections.md). The mode-neutral `File` annotation remains local. Ordinary scalar expression lowering cannot expose a handle. The [fallible lowering](../../src/check/lower/fallible.rs) shares control flow with `text.slice`. It tests a full native word for owners and a nonnegative length for static slices. A private sentinel never enters the success environment. Failure runs already registered cleanups for `try`, or enters the matching `err` suite.

[Owner lowering](../../src/check/lower/resources.rs) stores a verified local place, a transport slot and write permission. An explicit move closes one place and opens another with the same slot. A file keeps its acquisition mode across moves. Only collection mutability follows the destination binding. [Ownership analysis](../../src/check/ownership.rs) joins possible states across control flow, including back edges and early returns. A successful acquisition must be consumed on every exit. A failed close consumes the handle too. Retrying could affect a descriptor the kernel has reassigned.

## 🛡️ Borrow and iteration rules

- `vec.view` returns a two-word descriptor with the vector owner as parent. The existing backward loan analysis forbids mutation, growth, movement and release before the last possible use. This includes reborrows, forwarded origins and loans held through later call arguments.
- Iterator imports resolve to compiler markers. [Loop lowering](../../src/check/lower.rs) captures length or table capacity once. Each trip calls a checked lookup. A missing tag jumps to the increment, which skips tombstones and empty slots. A present tag yields a copied integer. A stack of active place IDs prevents invalidation inside nested loops. Cleanup on a true exit may consume an owner reserved before loop entry.
- A guarded `i32` counter can reach at most `i32::MAX - 1` inside the loop. [Interval widening](../../src/check/flow.rs) retains this threshold when an inner loop loses precision, then widens to the full maximum when a later state requires it. User arithmetic still needs proof or a checked operation.

## 🧱 Storage and growth

Both backends pass each handle as one 64-bit integer with a distinct compiler slot classification. A file encodes `fd + 1` so descriptor zero remains usable. A system collection handle points to a stable header containing a data pointer, length, capacity and original allocator limit. A successful system collection owns one header mapping and at most one current data mapping. The limit counts logical capacity per request. It excludes metadata and page rounding.

| Layout | Capacity units | Backing words | Invariant |
|---|---|---|---|
| Vector | Integers | `cap` | Only `[0, len)` is accessible |
| String | Bytes | `cap / 4 + (cap % 4 != 0)` | Only complete validated `str` values can extend the prefix |
| Map | Entries | `3 * cap` after a checked limit | Each slot holds state, key and value. Live keys are unique |

The [runtime](../../src/runtime/collections.c) checks sizes before multiplication. An unrepresentable map capacity fails before mapping. On construction failure, a partially allocated header is released. Growth allocates fresh zeroed storage before changing the original. The copy or rehash phase cannot request more storage. Only then can the old mapping be retired. Peak backing storage includes both mappings during growth. Linux overcommit, external termination and machine faults are outside the recoverable allocation contract.

The map uses unsigned multiplicative hashing and bounded linear probing. A lookup stops at an empty slot or after `cap` probes. Deletion leaves a tombstone. Insertion remembers the first reusable slot and searches on for an existing key. Rehashing visits only live entries. A full table still supports lookup, removal and replacement. A single operation has linear worst-case cost. Heavy collisions can make rehashing quadratic. This deterministic table has no collision resistance guarantee for adversarial inputs.

The [build driver](../../src/build.rs) includes the allocation helpers for collection programs and compiles the dynamic text write adapters only alongside the [I/O runtime](../../src/runtime/io.c). The borrowed native descriptor lasts one call. The source language never obtains a static `str` alias into growable storage. Both the emitted source and compiler flags participate in object caching.

## 🧪 Regression checks

```bash
cargo test --locked collections::
gcc -std=c11 -g -O1 -fsanitize=address,undefined -fno-omit-frame-pointer \
    -no-pie tests/runtime/collections.c -o target/collections-sanitized
target/collections-sanitized
```

[CLI tests](../../tests/native/collections.rs) exercise accepted programs, rejected ownership paths, effects and both Linux x86-64 backends. File tests run in temporary directories. The [C harness](../../tests/runtime/collections.c) substitutes a failing allocator, checks outstanding allocations and compares 5,000 mixed map operations against a dense reference table. Sanitizers cover that harness. They do not instrument the generated assembly or prove general memory safety.

To extend the API, register signatures and effects, classify access in `owner_argument`, update the runtime and test every success and failure edge. A borrowed result needs its origin recorded before the descriptor can enter a user environment. A new consuming method must handle transfer on both successful and failed calls.
