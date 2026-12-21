# Early SPython design notes

> Historical context for the scalar preview. Use the [Edition 1 specification](../specification.md) for current design decisions and the [user guide](../user/README.md) for runnable syntax.

**Status** · Working proposal plus a running scalar compiler. The name, Linux-first target, scalar types and ownership model are initial design choices. Only the features marked **implemented** are available in this preview.

## 1. What the programmer should be able to see

The source extension is `.spy`. For example, `examples/answer.spy` is a complete program.

A reader should be able to find every operation that can acquire storage, transfer ownership, block, suspend execution, enter foreign code or propagate failure. Python-style indentation and familiar function definitions keep surface syntax small. Types fix representation before ordinary code runs.

| Requirement | Enforceable rule | Preview status |
|---|---|---|
| Static types | No dynamic attribute lookup, truthiness or implicit numeric conversions | Implemented for i32 and bool |
| Native execution | Compile without a language interpreter in the final program | Implemented on Linux x86-64 and cross-built for AArch64 |
| No GC | Generated scalar programs use stack frames and registers | Implemented for scalars |
| Explicit allocation | Require allocator arguments and visible allocation effects for growing operations | Proposed. Heap operations unavailable |
| No hidden control flow | Explicit calls, branches and returns. No operator hooks, implicit exceptions or macro expansion | Implemented for the accepted subset |
| No preprocessor or user macros | Fixed syntax. Future generics receive typed compile-time parameters | Implemented syntax restriction. Generics proposed |
| Fast incremental compilation | Reuse independently generated object files | Implemented. Frontend and link still run |
| Mathematical checks | Reject unproved arithmetic bounds and contracts | Implemented with closed integer intervals |
| Formal correctness | Prove selected relations with independently checkable proof terms | Proposed |
| AI agents | Data-only diagnostics and IR, read-only checking, no build hooks in source | Basic JSON implemented |
| CUDA, structured tasks, self-hosting | Explicit device resources, bounded task lifetimes, staged bootstrap | Proposed |

## 2. Compiler architecture today

```mermaid
flowchart TD
  A[Source file] --> B[Python AST parser]
  B --> C[Collect signatures and ranges]
  C --> D[Check branches and calls]
  D --> E[Scalar instructions with named slots]
  E --> F[Direct x86-64 assembly]
  E --> G[Freestanding C11]
  F --> H[GNU assembler]
  G --> I[GCC or Zig CC]
  H --> J[Object cache]
  I --> J
  J --> K[Link Linux start code and functions]
  K --> L[ELF executable]
```

The frontend accepts only recognized nodes. A typed variable is a name for an existing slot. Every computed result receives a fresh slot. Branches end in returns, so no merge instruction is needed yet. Arguments evaluate left to right before a call. The direct generator spills values to a stack frame, aligning it to 16 bytes for calls. The first six scalar arguments use the System V integer argument registers. The C generator introduces temporaries so C argument evaluation order cannot reorder source calls. Both routes represent booleans with 0 and 1.

**Implementation limit.** The direct path emits assembly text and delegates encoding and linking. A future encoder must handle relocations, debug information, calling conventions and unwind policy. Treat test agreement across backends as evidence, never as equivalence proof.

### Range checks

For a parameter with no contract, begin with the full signed 32-bit interval. Intersect its range with each literal bound. Reject an empty interval. At a call, require the computed argument interval to fit the callee's declared domain. Assign the call result the declared output interval. Check every function body against its promise and reject recursive call cycles.

For addition the smallest sum uses both lower endpoints and the largest uses both upper endpoints. For subtraction use opposite endpoints. For multiplication consider all four products. The checker computes these with the host's arbitrary precision integers before deciding whether an operation fits. A successful comparison with a literal can narrow the interval in one branch, with the complementary fact in the other.

For instance, `x + 1` is safe in the branch `x < 0`, even with the full i32 input domain. Conversely `x - x` always equals zero but independent ranges lose that correlation. The current checker can reject it. The tool must distinguish a failed proof attempt from a concrete failing input. Loop invariants, symbolic equalities and user-supplied proofs need a richer logic.

### Incremental compilation

The current object key depends on the emitted unit, tool command and tool version. All functions are rechecked, even on cache hits. A signature or contract edit can invalidate callers semantically without changing their machine instructions. A failed check stops the build. The cache assumes consistent local tools and trusted storage. It does not authenticate files or track every ambient toolchain change.

The next step is a dependency graph with separate identities for the public type, contract, layout, generic body and generated implementation. Callers consume only the facts they use. Inlining introduces a body dependency. Keep diagnostics keyed to the current source spans when reusing semantic results. Benchmark an empty cache, a no-change build, a leaf edit, an exported contract change and a target switch on identical hardware.

## 3. Memory architecture for systems programming · proposed

Use a small set of ownership rules across all storage classes. Stack placement, heap ownership and arena placement describe where bytes live. Borrowing describes which accesses are valid. Keeping these decisions separate avoids coupling every API to one allocator.

| Form | Storage and access | Invalid operation |
|---|---|---|
| Fixed array | Inline with its owner | Returning a view of a dead local |
| Owned buffer | Unique handle obtained from an explicit allocator | Copying the handle or reading after a move |
| Shared view | Read-only for a bounded lifetime | Releasing the owner while a view remains live |
| Exclusive view | One active writer, with checked reborrows | Concurrent writer or overlapping read |
| Region | Bulk release of explicitly selected allocations | Resetting a region with escaping references |
| Append-only storage | Optional stable range with a declared capacity or reservation | Relocating or removing borrowed elements |

### A proposed API sketch

The following syntax is illustrative and will not compile with 0.1.

```text
def sum(data: view[i32]) -> Result[i32, Overflow]:
    total: i32 = 0
    for value in data:
        total = try checked_add(total, value)
    return ok(total)

def work(alloc: Allocator, count: usize) -> Result[i32, Error] effects(alloc):
    data = try Buffer[i32].zeroed(alloc, count)
    defer data.release()
    return sum(data.view())
```

`try` makes early failure visible. `defer` registers explicit cleanup for normal and error exits. It must appear in source. A resource handle must be consumed, transferred or scheduled for cleanup on every reachable path. Do not allow implicit arbitrary destructor calls. Reject dangling views at the point of release. A machine-level stack frame still consumes memory even when a function has no allocation effect.

### Lifetime inference and invalidation

```mermaid
flowchart LR
  A[Acquire storage] --> B[Unique owner]
  B --> C[Shared loans]
  C -->|Last use| B
  B --> D[Exclusive loan]
  D -->|Last use| B
  B --> E[Move to new owner]
  B --> F[Release]
  F --> G[Reject all later accesses]
```

Compute move paths and live loans on a control-flow graph. Associate each view with a set of possible roots. Propagate those roots through calls and aggregates. At a branch merge retain all possible origins. A returned view must be rooted in an eligible input or static storage. If two inputs could be the origin, infer the conservative common lifetime or expose the dependency explicitly in the public signature.

A growable vector may relocate its elements, so growth conflicts with live element borrows. A separate append-only container may permit growth under a stronger invariant. It must preserve addresses, prohibit mutation of existing borrowed ranges and prevent reset during a loan. A stable address alone does not justify two writers. Start with the stricter general rule and add the specialized container only after negative tests cover invalidation.

**Safety boundary.** Safe source should exclude out-of-bounds access, use after release, invalid initialization, conflicting writes and data races under stated assumptions. Leaks, exhaustion, deadlock and wrong specifications require separate analysis. Keep raw pointers, foreign calls, device drivers and allocator implementations in identified trusted modules. The current compiler has no pointer language or borrow checker. The scalar subset cannot establish full memory safety for future programs.

## 4. Effects, errors and explicit control · proposed

Infer effects for local functions. Require exported APIs to publish effects for allocation, IO, blocking, suspension, foreign calls and device work. A caller may only use allowed effects. A pure call cannot silently grow a buffer or initiate IO. A callback's effects flow to the caller. Avoid exceptions, implicit conversions that call user code, implicit async suspension and user-defined operator dispatch.

Provide distinct checked, wrapping and saturating numeric operations. An ordinary operation must be statically safe. A dynamic failure returns a typed result. Bounds checked by a caller can be carried in a bounded-index type. A compiler eliminating a check must preserve the same observable result on invalid input.

## 5. Lightweight concurrency · proposed

Begin with scoped tasks. An explicit scope supplies a scheduler and storage budget. Spawning consumes an owned value or borrows data that survives until join. Permit shared immutable inputs and disjoint mutable partitions. Put blocking IO on an explicit path. Model cancellation as a result and ensure a task cannot outlive borrowed state, including on error or cancellation.

A task stack or future frame needs memory. Charge that storage to a visible task pool or caller-provided arena. A full pool should produce a defined failure or an explicit wait. Benchmark task creation, scheduling latency, cancellation and peak storage. Race freedom cannot guarantee fairness or deadlock freedom.

## 6. AI-agent and CUDA design · proposed

### Agent tools

The implemented `check --json` operation parses and analyzes one file without running user functions. The IR command exposes named units. Next add stable diagnostic IDs, source ranges, expected and actual types, explicit proof obligations and machine-readable edit suggestions. Generated changes should pass a check, a focused test and a broader regression run. Never silently weaken a contract to make generated code pass. A resource-limited workspace remains important for untrusted inputs.

### GPU execution

```mermaid
flowchart LR
  A[Typed kernel subset] --> B[Check address spaces and launch bounds]
  B --> C[Device IR]
  C --> D[PTX backend]
  D --> E[CUDA driver]
  F[Host code] --> G[Explicit device buffers and transfer]
  G --> E
  E --> H[Completion event]
  H --> I[Return access to caller]
```

Start with one-dimensional elementwise kernels over equal-size buffers. Separate host, device, shared and thread-local memory in the type system. The host supplies the allocator, stream, launch dimensions and transfer direction. Require a bounds guard for partial blocks. Prevent freeing or reusing borrowed buffers until their completion event is observed. GPU launch can fail independently of execution. Surface both statuses.

The first acceptance case is vector addition covering empty, single-element and non-block-multiple lengths. Compare with a CPU implementation and explicitly define floating-point tolerances. Detect mismatched lengths before launch. Later add layouts, shapes, strides, mixed precision and library bindings. Native kernel generation and calling a CUDA library are different deliverables. Neither is implemented today.

## 7. Verification and self-hosting · proposed

Keep ordinary type, ownership and bounds checks mandatory. Add an optional solver for relational arithmetic, then proof replay for selected contracts. A timeout is inconclusive. An inconsistent assumption set is a specification error. Cache facts with the exact assumptions and semantics used. Report whether a claim concerns source, checked IR or emitted machine code. Verifying one layer leaves other translations to justify.

The bootstrap compiler currently depends on Python for parsing and analysis. Introduce strings, tagged unions, storage, modules and file IO before attempting self-hosting. Build a compiler written in SPython with the bootstrap compiler, use that result to compile itself again, then compare deterministic stage outputs and run both against the same positive and negative suite. Matching outputs alone do not prove correctness.

## 8. Implementation order and acceptance gates

| Milestone | Deliverable | Required evidence |
|---|---|---|
| 0.1 · implemented | Scalar contracts and Linux native generation | Both x86 paths agree, invalid inputs rejected, object reuse demonstrated, ARM64 ELF inspected |
| 0.2 | Fixed arrays, checked indexing, loops, tagged results | Empty, last and one-past-end cases, guaranteed initialization, overflow tests |
| 0.3 | Control-flow graph, moves, views, regions, allocators | Reject escape, double release, conflicting loans and reset during a borrow |
| 0.4 | Modules, explicit effects and incremental queries | Correct invalidation after API changes, measured clean and edited builds |
| 0.5 | Structured tasks and typed channels | Cancellation, disjoint writes, resource exhaustion and race tests |
| 0.6 | Device memory and one CUDA kernel | Hardware execution, CPU agreement, invalid-launch and lifetime tests |
| Later | Optional proof replay and self-hosting | Auditable assumptions, stage comparison and independent regression suite |

These milestones are priorities, not release dates. The next design decision is how fixed arrays and views should interact with control-flow analysis. It determines which safety claims remain enforceable when the language gains mutation.
