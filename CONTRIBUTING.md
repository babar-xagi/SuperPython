# 🤝 Contributing to SuperPython

Start with the [developer guide](doc/developer/README.md) and the [roadmap](ROADMAP.md). Use [the Rust compiler](doc/developer/rust-compiler.md) and the Python P0 reference to check compatibility.

1. Create a focused branch. Reproduce the issue with the smallest possible `.spy` example.
2. Add a test that checks the expected behavior or diagnostic. For changes to code generation compare both native paths.
3. Keep changes to the grammar, user guide, examples and specification consistent. Mark design-only features clearly.
4. Run the checks below from the repository root. Mention any skipped targets in the pull request.
5. Explain what changed, why it matters and how it was tested. Include timing methodology for performance claims.

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
python3 tests/parity.py target/release/spy
python3 -m unittest discover -s tests -v
python3 benchmarks/build.py --runs 2
git diff --check
```

Use four spaces and UTF-8 source files. Ruff can format and lint the Python code. Runtime users do not need it. Document invariants and design trade-offs near the code that depends on them.

Keep caches, built executables, development toolchains, secrets and upstream compiler checkouts out of commits. Report unexpected behavior with compiler arguments, Python version, target, backend and the smallest relevant diagnostic.
