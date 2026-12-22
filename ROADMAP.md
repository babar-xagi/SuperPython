# 🗺️ Roadmap

The [Edition 1 specification](doc/specification.md) defines the target language. Milestones below describe dependencies and acceptance criteria. They carry no release dates.

| Stage | Objective | Exit criteria |
|---|---|---|
| ✅ P0 reference | Preserve the Python scalar compiler | Both x86-64 paths agree on examples. Invalid fixtures fail. Object cache behavior is tested |
| ✅ P0 Rust frontend | Parse the documented P0 subset independently of Python | Match accepted and rejected fixtures, ranges and source locations |
| ✅ P0 native parity | Generate native code from checked Rust IR | Compare executable behavior with the reference, including signed boundaries and nested calls |
| ✅ Rust · checked control flow | Local arrays, lexical slices, mutable variables and loops | Exercise both native paths and reject invalid bounds, loans, types and exits |
| ✅ Rust · Typed errors | Scalar `Result` and `Option`, checked arithmetic, `get`, `try` and exhaustive `match` | Test both variants, early propagation, missing handlers and numeric boundaries on both backends |
| Next · Ownership | Add borrowed signatures, moves, regions and explicit allocator effects | Reject stale loans, double releases and release while borrowed |
| Incremental analysis | Track dependencies across modules and toolchain changes | Match clean rebuilds after body, interface, contract and target edits |
| Specialized profiles | Add system interfaces, scoped tasks, CUDA and optional proof replay separately | Pass each profile's acceptance tests, including device tests on real hardware |
| Self-hosting | Build the compiler in SPython | Compare staged builds and run the same conformance suite on each stage |

## Design review

Every proposal should describe where storage comes from, who owns it, how control can leave, what can fail, and which claims the compiler can establish. Include one counterexample the compiler must reject and one valid program it must preserve.
