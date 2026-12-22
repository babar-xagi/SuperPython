# 🧪 Example catalog

Run commands from the repository root. Successful programs return their answer in the process exit status.

| File | What to inspect | Expected behavior |
|---|---|---|
| [answer.spy](answer.spy) | Input and output ranges across functions | Returns 42 |
| [choose.spy](choose.spy) | Boolean arguments and a branch | Returns 7 |
| [guard.spy](guard.spy) | Narrowing the input range before addition | Returns 42 |
| [checked.spy](checked.spy) | Rust · arithmetic, `try` and two error categories | Returns 42 |
| [lookup.spy](lookup.spy) | Rust · `get` and exhaustive `Option` matching | Returns 42 |
| [unhandled.spy](unhandled.spy) | Rust · discarded `Result` | Compiler rejects line 3 |
| [window.spy](window.spy) | Rust · edit a slice with `for` and sum it with `while` | Returns 42 |
| [search.spy](search.spy) | Rust · `elif`, `continue`, `pass` and `break` | Returns 42 |
| [bounds.spy](bounds.spy) | Rust · third iteration exceeds a two-element slice | Compiler rejects line 6 |
| [overflow.spy](overflow.spy) | Missing upper bound in an unrestricted function | Compiler rejects line 3 |

```bash
python3 spc.py build examples/choose.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 7
```

Compare `python3 spc.py check examples/overflow.spy` with `python3 spc.py check examples/guard.spy`. The former is an intentionally failing fixture. Its line numbers and byte offsets are referenced by the [specification](../doc/specification.md).

[Typed errors walkthrough](../doc/user/typed-errors.md) · [Arrays and loops walkthrough](../doc/user/arrays-and-loops.md) · [User guide](../doc/user/README.md)
