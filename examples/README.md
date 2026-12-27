# 🧪 Example catalog

Run commands from the repository root. Successful programs return their answer in the process exit status.

| File | What to inspect | Expected behavior |
|---|---|---|
| [answer.spy](answer.spy) | Input and output ranges across functions | Returns 42 |
| [choose.spy](choose.spy) | Boolean arguments and a branch | Returns 7 |
| [guard.spy](guard.spy) | Narrowing the input range before addition | Returns 42 |
| [hello.spy](hello.spy) | Rust · checked UTF-8 slicing and stdout | Prints `🐍 SPython #7` and returns 42 |
| [numbers.spy](numbers.spy) | Rust · integer limits and floating arithmetic | Returns 42 |
| [nested.spy](nested.spy) | Rust · nested generics, field update and enum payload | Returns 42 |
| [select.spy](select.spy) | Rust · specialize a function for text, `u64` and `f32` | Returns 42 |
| [echo.spy](echo.spy) | Rust · one stdin transfer and byte output | Echoes up to eight bytes and returns the count on success |
| [generic_collections.spy](generic_collections.spy) | Rust · [generic owners](../doc/user/generic-collections.md) | Moves a vector through a generic function and consumes a map in a typed lookup. Returns 42 |
| [region_collections.spy](region_collections.spy) | Rust · region growth | Shares a custom allocator between three collections and checks the cursor. Returns 42 |
| [transfer.spy](transfer.spy) | Rust · run in a fresh directory | Creates `transfer.txt`, transfers write permission and checks close. Returns 42 or 1 if the path exists |
| [collections.spy](collections.spy) | Rust · [collections](../doc/user/collections.md) | Grows a vector and sums entries through map iteration. Returns 42 |
| [string.spy](string.spy) | Rust · owned UTF-8 | Appends, iterates and prints `🐍 SPython` with a newline. Returns 42 |
| [handles.spy](handles.spy) | Rust · run in a fresh directory | Creates `pair.txt`, reads back `AB` and closes both handles. Returns 42 or 1 when the path exists |
| [files.spy](files.spy) | Rust · [run in a fresh directory](../doc/user/standard-library.md) | Creates `message.txt`, prints `hello` and returns 42. An existing path returns 1 |
| [modules/main.spy](modules/main.spy) | Rust · import [readings](modules/lib/readings.spy), copy a struct and match an enum | Returns 42 |
| [generics.spy](generics.spy) | Rust · generic records, variants and functions | Returns 42 |
| [packet.spy](packet.spy) | Rust · transfer a buffer field and release it | Returns 42 |
| [origins.spy](origins.spy) | Rust · two possible origins for a shared view | Returns 42 |
| [arena.spy](arena.spy) | Rust · reset, reuse and zeroing | Returns 42 |
| [inline_arena.spy](inline_arena.spy) | Rust · borrow a local array for a region | Returns 42 |
| [custom.spy](custom.spy) | Rust · placement callback and public effect contract | Returns 42 |
| [hidden.spy](hidden.spy) | Rust · helper allocates inside an empty effect bound | Compiler rejects line 8 |
| [ownership.spy](ownership.spy) | Rust · explicit allocation and deferred release on both exits | Returns 42 |
| [borrow.spy](borrow.spy) | Rust · inferred return origin and edit after last read | Returns 42 |
| [moved.spy](moved.spy) | Rust · read through the old buffer binding after transfer | Compiler rejects line 8 |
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

[Standard library](../doc/user/standard-library.md) · [Data and modules](../doc/user/data-and-modules.md) · [Regions and effects](../doc/user/regions-and-effects.md) · [Ownership walkthrough](../doc/user/ownership.md) · [Typed errors walkthrough](../doc/user/typed-errors.md) · [Arrays and loops walkthrough](../doc/user/arrays-and-loops.md) · [User guide](../doc/user/README.md)
