# 🗺️ Roadmap

The [Edition 1 specification](doc/specification.md) defines the target language. Milestones below describe dependencies and acceptance criteria. They carry no release dates.

| Stage | Objective | Exit criteria |
|---|---|---|
| ✅ P0 reference | Preserve the Python scalar compiler | Both x86-64 paths agree on examples. Invalid fixtures fail. Object cache behavior is tested |
| ✅ P0 Rust frontend | Parse the documented P0 subset independently of Python | Match accepted and rejected fixtures, ranges and source locations |
| ✅ P0 native parity | Generate native code from checked Rust IR | Compare executable behavior with the reference, including signed boundaries and nested calls |
| ✅ Rust · checked control flow | Local arrays, lexical slices, mutable variables and loops | Exercise both native paths and reject invalid bounds, loans, types and exits |
| ✅ Rust · Typed errors | Scalar `Result` and `Option`, checked arithmetic, `get`, `try` and exhaustive `match` | Test both variants, early propagation, missing handlers and numeric boundaries on both backends |
| ✅ Rust · Ownership preview | Buffer moves, borrowed signatures, inferred last use, Linux allocator and `defer` | Reject escaped loans, stale access, double release and missing cleanup on control-flow edges |
| ✅ Rust · Regions and effects | [Local arenas, custom placement, effect bounds and explanation reports](doc/user/regions-and-effects.md) | Reject stale generations, invalid placement and hidden allocations. Trace transitive calls and cleanup |
| ✅ Rust · Data and modules | [Structs, enums, finite generics, imports and extended ownership](doc/user/data-and-modules.md) | Test native layouts and dependency edits. Reject incomplete matches, private imports, moved fields and invalid origins |
| ✅ Rust · Standard library foundation | [Static UTF-8 text, scalar widths, nested data, Linux I/O and diagnostics](doc/user/standard-library.md) | Test both backends, invalid UTF-8 boundaries, numeric limits, I/O effects and short transfers |
| ✅ Rust · Collections and file handles | [Integer vectors and maps, growable UTF-8, shared iteration and file ownership](doc/user/collections.md) | Reject stale views and leaked handles, verify allocation rollback, collisions, growth and both native backends |
| ✅ Rust · Generic collections and transfers | [Cell types, system owner calls, file capabilities, regional collections and bounded library operations](doc/user/generic-collections.md) | Verify cross-module transfer, arena rollback, typed iteration, integer boundaries and rejection of stale or escaping owners |
| ✅ Rust · Incremental builds | [Dependency graph, checked units, parallel objects and link reuse](doc/user/incremental.md) | Compare clean and edited builds, track tool changes and report two-module and 100-module timings |
| Extended data and allocation | Wider payloads, aggregate elements, generic factories and region-aware calling conventions | Preserve ownership across aggregate calls and reject mismatched release capabilities |
| Incremental analysis follow-up | Reuse parsed modules and reduce whole-snapshot I/O | Improve private edit latency on larger projects while preserving clean-build diagnostics |
| Specialized profiles | Add system interfaces, scoped tasks, CUDA and optional proof replay separately | Pass each profile's acceptance tests, including device tests on real hardware |
| Self-hosting | Build the compiler in SPython | Compare staged builds and run the same conformance suite on each stage |

## Design review

Every proposal should describe where storage comes from, who owns it, how control can leave, what can fail, and which claims the compiler can establish. Include one counterexample the compiler must reject and one valid program it must preserve.
