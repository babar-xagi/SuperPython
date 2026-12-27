# 🛠️ Module resolution, data layout and ownership

The Rust compiler uses one checked program for all imported definitions. The Python implementation stays at P0. See the [user guide](../user/data-and-modules.md) for runnable examples.

```mermaid
flowchart TD
    A[Entry file and source root] --> B[Load imports and check paths]
    B --> C[Collect private and public names per module]
    C --> D[Register concrete layouts and parse function bodies]
    D --> E[Collect signatures and declared origins]
    E --> F[Lower constructors, projections, matches and moves]
    F --> G[Check loans, owners, results, ranges and effects]
    G --> H[Explain source evidence]
    G --> I[Emit direct assembly or C11]
```

## 📂 Source identity

[Project loading](../../src/parser/project.rs) stores a source snapshot for each file. A position carries a file index and one-based line and byte column. Canonical paths identify loaded modules. The active stack supplies cycle diagnostics. Components are identifiers beneath the common root. The loader rejects symbolic path aliases and, on Unix, repeated device and inode identities under different paths. The maximum import depth is 64 files. Use a trusted checkout, as these checks do not isolate concurrent filesystem changes.

[Declaration collection](../../src/parser/declarations.rs) records names and suite offsets before parsing bodies. Each dependency contributes only its declared exports. Native names encode module component lengths to distinguish a dotted path from an underscore inside an identifier. Root function names retain the P0 convention. Generic symbols encode the concrete parameter list. The report exposes a readable qualified name separately.

A build rechecks the dependency graph. It reuses existing per-function native objects when the emitted input and toolchain key match. Even a change that preserves machine code can alter an effect bound or report. Multi-file report revisions hash the sequence of paths, lengths and source bytes. Single-file reports preserve the source digest used in Milestone 5.

## 🧬 Specialization and representation

The base domain consists of two scalar types. [Additional scalar and text candidates](standard-library.md) are lowered when called. For one or two parameters the parser checks two or four concrete declarations. Generic calls select a unique matching signature after lowering arguments once, with the expected return type when available. Each base specialization goes through the ordinary checks, even when uncalled. This simplifies validation and costs extra compilation for unused bodies. There is no runtime type dictionary.

[Value lowering](../../src/check/lower/data.rs) uses a nominal layout index for each concrete data type. The preview ABI represents a copyable value as four 32-bit cells. Unused cells are zero. A struct stores fields in declaration order. An enum uses cell zero for a zero-based tag and the following cells for the optional payload. A matching arm interprets the payload with the variant’s static type. The last exhaustive arm needs no discriminant test.

| Instruction | Interpretation |
|---|---|
| `aggregate dst fields` | Initialize the leading cells from scalar slots and clear the remainder |
| `field dst value index` | Read one statically selected cell |
| `set_field value index src` | Update a checked mutable struct field |

[Range analysis](../../src/check/flow.rs) tracks the nominal type and four cell intervals separately. Construction, copies and updates propagate intervals. Arguments and returned data start with unknown cell values. Projection restores the declared scalar domain. The extra analysis slot is outside the 16-byte calling convention.

[Direct assembly](../../src/emit.rs) places cell zero at the lowest address. Two integer registers transport a value, with `rax` and `rdx` for returns. The optimized backend emits an equivalent C11 struct and delegates target ABI details to the native compiler. This internal layout has no stable foreign ABI guarantee.

## 🛡️ Ownership invariants

[Owning record lowering](../../src/check/lower/records.rs) gives each buffer field its own linear place. These records bypass the copyable representation. Both whole-record and field moves reuse ordinary ownership transitions. Each destination retains its descriptor and region dependency. Joining predecessor states catches a partial move on one path followed by an unconditional whole-record use. A deferred field release reserves that owner until cleanup.

[Borrowed returns](../../src/check/lower/memory.rs) resolve origin names to parameter indices at signature collection. Each returned view must have only eligible input roots, including those inherited from earlier calls. At the caller, the result keeps one parent plus any additional possible input loans. Copies and reborrows propagate these dependencies. Each access records reads of the other roots, so ordinary backward liveness protects all of them through final use. No runtime origin tag or reference counter is needed.

## 🧪 Verification

```bash
cargo test --locked --test native data::
cargo build --locked
target/debug/spy explain examples/modules/main.spy --function lib.readings.measure
target/debug/spy ir examples/generics.spy --json
```

[Integration tests](../../tests/native/data.rs) cover visibility, aliases, dependency edits, nominal identity, exhaustive dispatch, register boundaries, generic body errors, partial moves, region resets, reborrows and origin forwarding. Native tests exercise both x86-64 backends. Cross-building alone cannot validate execution on a different CPU.
