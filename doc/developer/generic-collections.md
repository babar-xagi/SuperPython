# ⚙️ Generic collection lowering and transfer safety

The [language guide](../user/generic-collections.md) describes the accepted syntax. This note follows the compiler checks and the native representation.

## 🧭 Type resolution

```mermaid
flowchart TD
    A[Parse owner and cell types] --> B{Call kind}
    B -->|Library| C[Specialize receiver and payload types]
    B -->|Generic function| D[Select unique signature from argument and result types]
    C --> E[Evaluate arguments in source order]
    D --> E
    E --> F[Check live loans and pending moves]
    F --> G[Verify flow, tags and effects]
    G --> H[Direct x86-64 or optimized C11]
```

- [Parsing](../../src/parser.rs) distinguishes explicit constructor arguments from ordinary indexing after standard import resolution. An annotation can specialize an untyped constructor. Explicit constructor arguments must agree with the destination.
- [Resource types](../../src/syntax.rs) carry the vector component or the map key and value. [Signature specialization](../../src/check/lower/specialize.rs) changes only the affected arguments and results. A lookup returns `Option[V]` and a vector set returns `Result[T, Bounds]`. The flow pass retrieves the same signature by destination slot. Each operation shares one C implementation across element types.
- [Generic declarations](../../src/parser/declarations.rs) retain the two base types and add candidate signatures for collection functions across a finite domain of seven cell types. A two-parameter declaration has at most 49 combinations. Parsing candidates costs frontend time. Lowering and code generation of additional candidates happen only when reachable from checked calls. A type also used in a more restricted layout can rule out a candidate.
- [Native emission](../../src/emit.rs) preserves the bit pattern of every cell. Wider transport slots use the low 32 bits at a library boundary. Extracting a signed payload sign-extends it. Unsigned extraction zero-extends it, including `u32::MAX`. The upper 32 bits of a scalar tag remain independent of its data. Changing this representation requires coordinated work on both targets and the flow pass.

## 🔒 Interprocedural ownership

[Transfer lowering](../../src/check/lower/transfer.rs) chooses the target before evaluating arguments. A user owner parameter consumes a named `move`. Its temporary obligation is live throughout later argument evaluation. A subsequent error edge cannot silently bypass the call. A borrowed receiver is checked again at the call boundary in case a later expression consumed it. The callee opens a separate linear place on entry and must transfer or release it on every path.

An infallible return moves one resource. A factory's signature records a single failure category and uses a zero native word as the failure sentinel. The success value is a nonzero pointer or a descriptor encoded as `fd + 1`. [Fallible lowering](../../src/check/lower/fallible.rs) opens the receiving place only on the success edge. The sentinel never becomes a regular scalar. Reader and writer types remain distinct at the boundary. Region owners cannot enter these paths because the signature does not carry their pool provenance.

## 🧱 Regional storage

```mermaid
flowchart LR
    A[Capacity and layout] --> B[Checked word count]
    B --> C[Placement policy and bump]
    C --> D{Fits?}
    D -->|Yes| E[Initialize or copy live entries]
    E --> F[Publish current extent]
    D -->|No| G[Keep cursor and old data]
    G --> H[Existing capacity or AllocError]
```

[Region lowering](../../src/check/lower/arena.rs) uses the buffer bump instruction and existing policy call. The compiler keeps the pool identity on the local owner across moves. This lets the same [ownership pass](../../src/check/ownership.rs) reject premature reset or release. The header occupies 24 bytes on the supported 64-bit targets. Direct emission reserves an extra alignment cell. Optimized C uses an automatic header. No extra mapping holds the header.

The [runtime](../../src/runtime/collections.c) computes the word count before changing the cursor. A negative count forces a failed bump for invalid or already-covered growth. A pure custom policy may still be evaluated with this sentinel. The runtime distinguishes a covered request from failure without reading an invalid pointer. Fresh storage receives only the live elements. Maps rehash into zeroed slots using integer indexing so an inline array can start at any word offset. Regional headers use a negative limit marker, which prevents the system release path from unmapping pool storage.

The region path exposes allocation through `Bump` and retirement through the growth instruction. Retired bytes remain occupied. The compiler checks source ownership and effects. Platform ABI correctness, actual copying, probing and kernel behavior depend on the trusted runtime.

## 🧪 Verification

```bash
cargo test --locked generic_collections::
cargo test --locked collections::
cargo clippy --locked --all-targets -- -D warnings
```

The [new tests](../../tests/native/generic_collections.rs) include cross-module calls, wrong-mode files, failure before transfer, typed iteration, high unsigned values, placement rejection, reuse after reset and borrowed views. The [allocator harness](../../tests/runtime/collections.c) also exercises an odd-offset inline table, rollback and release under the [sanitizer command](collections.md). AArch64 cross-compilation checks object generation and linking. Execution requires a compatible host or emulator.
