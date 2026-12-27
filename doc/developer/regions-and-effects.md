# 🧩 Region and effect analysis

This guide describes the Rust preview. See the [language examples](../user/regions-and-effects.md) for syntax and [ownership](ownership.md) for the existing loan analysis.

```mermaid
flowchart TD
    P[Parse signatures and optional effect sets] --> L[Lower expressions and expand cleanup edges]
    L --> R[Check live loans and dependent owners]
    R --> F[Check result handling and ranges]
    F --> D[Reject cycles and collect callee-first order]
    D --> E[Verify effects and placement policies]
    E --> X[Explain checked units]
    E --> G[Apply allocation gate when requested]
    G --> N[Emit native assembly or freestanding C11]
```

The optional allocation gate also runs before inspection commands. All commands analyze the same source snapshot. New effect errors stop the build before the object cache is consulted.

## 🧱 Region identity

[Lowering](../../src/check/lower/arena.rs) binds a local pool to an owner, cursor slot, creation instruction and optional exclusive loan. Moving a backing buffer consumes the original binding. An inline edit materializes a descriptor, invalidates interval facts for the array and keeps the loan live through a final access on release. This protects against reading the original array while children can write to it.

The compiler associates a child descriptor’s base slot with the pool’s owner ID in `Unit.regions`. Each newly opened child place, including the destination of a move, carries that ID. Child descriptors use the existing pointer and element count layout. A policy sees three integers and cannot synthesize a descriptor.

The [owner worklist](../../src/check/ownership.rs) joins possible states across predecessors, including back edges. At a reset, explicit pool move or deferred finish, every dependent owner must be definitely dead. An owner reserved for deferred cleanup still counts as live. Backward loan liveness separately rejects a move or release that would strand a loan. Because no dependent may cross a reset, the cursor can restart without storing generation numbers at runtime. Escaping by value through the ordinary system-buffer ABI would lose this provenance, so lowering rejects those calls and returns.

## ⚙️ IR and native operations

| JSON instruction | Semantics |
|---|---|
| `["arena", id, base, cursor, policy, borrowed]` | Initialize cursor to zero. The policy is a function name or null |
| `["arena_allocate", dst, base, cursor, start, count]` | Check the candidate offset and count. On success, initialize a descriptor, zero its elements and advance the cursor |
| `["retire", base]` | End a child or borrowed pool obligation without unmapping storage |
| `["reset", id, cursor]` | Begin a new generation by setting the cursor to zero |

A custom placement call precedes the allocation instruction. Default placement reads the cursor directly. Both [emitters](../../src/emit.rs) require nonnegative count and start at least equal to the cursor. Checking the count against the remaining capacity by subtraction avoids overflowing `start + count`. A start beyond capacity leaves negative space, so even an empty request fails. Only the success edge opens a child. The C11 path uses volatile element stores to avoid importing libc. Direct x86-64 uses `rep stosd`. A release of a moved backing buffer uses the existing Linux helper once. Programs containing only borrowed arenas need no mapping helpers.

## 🔍 Effects and evidence

The [effect pass](../../src/check/effects.rs) visits checked functions after their callees. The preview still rejects recursive call cycles. The parser rejects missing public bounds, duplicate effect names and unknown effects. The JSON report exposes five sets per function.

| Field | Derivation |
|---|---|
| `declared` | Source annotation, null when omitted |
| `direct` | `alloc` on system or arena requests, `free` on release, retire or reset and `block` plus `io` on [standard transfers](standard-library.md) |
| `observed` | Direct set union the observed sets of callees |
| `required` | Direct set union the published bounds of callees |
| `published` | Declared bound if present, otherwise the required set |

Every required effect must be permitted by the declaration. Even an unused placement policy must publish an empty set. Analysis includes lowered cleanup calls on every exit and conservatively includes conditional code. Observed means present in the checked implementation. It is independent of execution counts. The allocation path shows one witness, preferring concrete requests and ending at a declared bound when no request is visible.

[Report generation](../../src/explain.rs) records a SHA-256 source revision, profile, target, backend and selected functions. `evidence` rows carry an IR index, one-based line and byte column, end of source line, trimmed source, static or runtime classification, description, effect, optional callee details and a cleanup flag. The same source cleanup can appear at several IR indices. `branches` counts conditional jumps in the checked IR. Backend guards may add machine branches. Payload estimates are for requests only. Runtime allocation success, peak memory, termination and proof replay are outside the static guarantee.

## 🧪 Regression checks

```bash
cargo test --locked --test native regions::
cargo build --locked
target/debug/spy ir examples/custom.spy --json
target/debug/spy explain examples/arena.spy --function work --json
```

[Integration tests](../../tests/native/regions.rs) execute valid programs on both Linux x86-64 paths and verify diagnostics before emission. When changing lifetime rules, keep a success and failure case for each exit edge. When adding a runtime primitive, update the direct effect classifier and evidence rendering together.
