# 🦀 Compiler ownership and memory model

Read [the user guide](../user/ownership.md) for the supported syntax. The implementation uses explicit control-flow edges for cleanup and static dataflow for access permissions. The generated program needs no reference counts or garbage collector.

```mermaid
flowchart TD
    A[Parse names, move and defer] --> B[Lower scopes and materialize cleanup edges]
    B --> C[Build predecessor and successor lists]
    C --> D[Backward loan liveness]
    D --> E[Forward owner states]
    E --> F[Result handling and interval analysis]
    F --> G[Direct x86-64]
    F --> H[C11 via GCC or Zig]
    G --> I[Linux allocation helpers when needed]
    H --> I
```

## One identity per binding

[Memory lowering](../../src/check/lower/memory.rs) creates an identity for each owner or loan. Each loan stores a parent, a backing root, an access mode and a source position. Subranges retain their root. A move changes the owning binding while preserving the allocation. [Local scalar references](../../src/check/lower/references.rs) reuse the target slot. An explicit `read` copies a snapshot.

A borrowed return creates a dependency on the caller’s corresponding argument. Reject local roots, owning inputs, ambiguous signatures and returned edits. Access events keep argument loans live until all arguments have been evaluated. A moved argument has a temporary ownership obligation until the call begins, so a later failed `try` cannot strand a resource.

## Two checks on the same graph

[ownership.rs](../../src/check/ownership.rs) builds edges from conditional branches, jumps, fallthrough and returns.

1. **Backward liveness.** A use adds its loan to the live set. Crossing the loan’s creation removes it. Predecessors accumulate unions until stable, including loop back edges. A read conflicts with a live exclusive loan. Writing, moving and releasing also conflict with readers. An access through a child may use its parent permission. Access through the parent is constrained by the live child.
2. **Forward ownership.** Each linear identity starts dead. Opening it makes it live. A move consumes a live owner. A deferred move reserves it until the cleanup edge consumes it. Joins union possible states, so a path on which a binding is dead prevents unconditional use. Reject overwriting live owners on loop re-entry and every exit with a remaining obligation. Diagnose unsafe uses before reporting downstream leaks.

This analysis follows structural branches conservatively. It does not attempt to prove two different index ranges disjoint. [Interval analysis](../../src/check/flow.rs) forgets stack element facts after an edit call. Indirect elements receive their full scalar range. An immutable loop index retains its upper-bound relationship to a captured length slot even after widening.

## Cleanup edges

The lowerer records a cleanup stack mark for each block and loop. Each registration captures binding identities. On a transfer it emits calls from the top down to the exit’s mark. It truncates the compile-time stack only after lowering the whole suite so a sibling path still sees enclosing registrations. The failed-`try` edge uses the same mechanism as `return`. The successful allocation edge opens the owner after the failure branch.

Inspect `spy ir examples/ownership.spy --json`. Place IDs and value slots are separate number spaces.

| Operations | Meaning |
|---|---|
| `storage`, `owner`, `borrow` | Place ID, root ID, parent ID, exclusivity and source line |
| `read`, `write`, `move` | Access or consume an identity |
| `defer_move`, `consume_deferred` | Reserve an owner and consume it at cleanup |
| `allocator`, `buffer_zeroed` | Set the request limit and acquire a descriptor with a separate success flag |
| `describe`, `invalidate` | Construct a descriptor or forget element facts after an edit |
| `release` | Invoke the memory release helper |

See [data and modules](data-and-modules.md) for field moves and how the checker retains several possible origins of returned views.

See [regions and effects](regions-and-effects.md) for child descriptors, borrowed backing storage and arena cleanup.

## Native layout and allocation

[Both emitters](../../src/emit.rs) use a pointer and signed 32-bit element count per descriptor. The direct path uses two register words for each descriptor and returns it in RAX and EDX. C11 uses a structure with the target ABI. A zero offset preserves a null empty-buffer pointer without C pointer arithmetic. Stack array element zero occupies the lowest address and the stride is four bytes. Any slice offset is applied once when preparing an argument.

The [build driver](../../src/build.rs) links the [x86-64](../../src/runtime/x86_64.s) or [AArch64](../../src/runtime/aarch64.s) helpers when the program allocates or releases system buffers. A positive count within the configured limit is widened to 64 bits before multiplication by four. One private anonymous Linux mapping supplies zeroed, readable and writable pages. The OS may round storage to pages. A negative count or limit, excess count or failed mapping produces `AllocError`. Empty requests bypass mapping. Release uses the original descriptor and skips the syscall for an empty buffer. The current release primitive assumes a valid compiler-produced mapping and has no recoverable OS error channel.

[Native tests](../../tests/native/memory.rs) cover use after transfer, missing cleanup, branch merges, borrow escapes, early propagation, limit failure, zero-length buffers, register passing, returned views, final argument values and reverse cleanup order. Run `cargo test --locked memory::` for this group.
