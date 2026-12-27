# 🧩 Incremental compiler internals

Milestone 10 splits reuse into three decisions. A checked function, a native object and a linked program answer different questions. Their lifetimes overlap, but a new proof need not change a single byte of executable code.

```mermaid
flowchart TD
    P[Read and resolve every imported source] --> R{Exact build receipt and intact outputs?}
    R -->|Yes| Done[Return executable]
    R -->|No or incremental check| S[Collect signatures and layouts]
    S --> T{Definition and dependencies unchanged?}
    T -->|Yes| U[Load checked unit]
    T -->|No| L[Lower and verify local ownership, handling and flow]
    U --> G[Complete specialization worklist]
    L --> G
    G --> V[Reject cycles and recompute effects and allocation policy]
    V -->|Check| Save[Publish successful semantic snapshot]
    V -->|Build| O[Emit units and validate native objects]
    O --> W[Compile misses in parallel]
    W --> K{Same ordered link inputs and intact program?}
    K -->|No| Link[Link to scratch and rename]
    K -->|Yes| Save
    Link --> Save
```

## 1. Source and graph

[Project loading](../../src/parser/project.rs) resolves aliases, enforces the source root, checks visibility and records direct file imports. [Graph reporting](../../src/graph.rs) presents sorted forward and reverse edges from `Unit::dependencies`. Include `Arena` policy references even if no bump calls them. Ordinary call instructions also retain the actual specialization selected by the checker. Standard library contracts are part of the compiler build.

The [driver](../../src/main.rs) separates projects by canonical entry and explicit source root. A build revision covers the compiler identity, project key, paths and content digests of all loaded sources, backend, target and `--deny-alloc`. It uses the same source buffers as the parser. Worker count has no semantic meaning. The Cargo [build script](../../build.rs) fingerprints the sorted source tree including runtime files, the manifest, lockfile, build script, Rust target and profile.

## 2. Semantic reuse

[Incremental analysis](../../src/check/incremental.rs) stores one successful snapshot per project at `<out>/.spy/<project>.units`. It includes these inputs.

| Key | Inputs | Invalidation |
|---|---|---|
| Context | Compiler identity, layouts, constructor tables, generic candidates and their interfaces | All units when a shared identity changes |
| Definition | Resolved syntax, contracts, visibility and source positions | Edited or shifted unit |
| Dependency | Symbol, normalized signature including ranges, failure and borrowed origins, visibility and explicit effects | Direct consumers of a changed or missing interface |

The [checker](../../src/check.rs) recollects signatures before reuse. A valid cached `Unit` skips lowering, ownership, error handling and local flow analysis. It keeps instruction positions and cleanup sites. Temporary native-call signatures are used only by local flow analysis. Calls from cached units still enqueue required on-demand variants. Entries absent from the resulting program drop out on publication.

A private function can acquire an inferred effect with no signature edit. Every non-exact run therefore traverses the complete call DAG in callee-first order, checks cycles, recomputes observed and required effects, validates policies and applies the entry allocation gate. A failed check or link never publishes new semantic success. Plain `check` and inspection bypass persistence. The current checker has the same scalar and layout rules on both supported 64-bit targets. Include the target in the semantic context before adding target-dependent type rules. Inlining would also require dependencies on the selected implementation body.

## 3. Native work

The [native driver](../../src/build.rs) selects runtime groups in one IR pass. It emits assembly or C per function on non-exact builds. Object names derive from compiler identity, emitted input, tool, flags, version and toolchain stamp. Each target/backend directory has its own objects and `link.cache`. The [receipt](../../src/build/receipt.rs) binds the revision to ordered object keys and byte digests, the program digest, tool stamps and function list.

Workers take likely misses first and verify previous object digests in parallel. Older object versions use checksum sidecars. Workers write private scratch files and return results in original job order for deterministic linking and diagnostics. If all ordered inputs and the executable still match, a contract-only edit can skip linking. An exact build checks program and object contents before skipping semantic analysis, generation and tool invocations.

On Linux, tool stamps use resolved paths, device and inode, size, modification and change times and selected environment variables. Version queries are reused for matching tools. Tool stamps do not cover every internal compiler binary, wrapper dependency or SDK file. Force a refresh after those changes.

## 4. Failure boundaries and tests

[Cache I/O](../../src/cache.rs) prefixes serialized data with a SHA-256 digest and publishes complete files by rename in the destination directory. Missing or damaged records fall back to normal work. A cache write error can reduce future reuse. Native compilation and link errors remain fatal. Keep output directories trusted. Digests provide no authentication or protection from malicious local writers.

Concurrent identical builds can publish equivalent results. Each target/backend has one final program path, so use separate roots for concurrent revisions. Snapshots are whole-project JSON files. Parsing, validating object bytes, snapshot I/O and relinking can dominate small body edits. There is no background daemon, eviction policy or incremental parser.

Run `cargo test --locked --test native incremental` for [regression cases](../../tests/native/incremental.rs). Use the [benchmark guide](../../benchmarks/README.md) to compare cold, unchanged, implementation and interface edits. CI checks the expected work and program exit statuses independently of timing.
