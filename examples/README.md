# 🧪 Example catalog

Run commands from the repository root. Successful programs return their answer in the process exit status.

| File | What to inspect | Expected behavior |
|---|---|---|
| [answer.spy](answer.spy) | Input and output ranges across functions | Returns 42 |
| [choose.spy](choose.spy) | Boolean arguments and a branch | Returns 7 |
| [guard.spy](guard.spy) | Narrowing the input range before addition | Returns 42 |
| [overflow.spy](overflow.spy) | Missing upper bound in an unrestricted function | Compiler rejects line 3 |

```bash
python3 spc.py build examples/choose.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 7
```

Compare `python3 spc.py check examples/overflow.spy` with `python3 spc.py check examples/guard.spy`. The former is an intentionally failing fixture. Its line numbers and byte offsets are referenced by the [specification](../doc/specification.md).

[User guide](../doc/user/README.md)
