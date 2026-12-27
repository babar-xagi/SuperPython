# 🛡️ Result, Option and safe lookups

Use the Rust `spy` compiler. A function can return a value, report a typed failure, or represent an absent value. The caller chooses what happens next.

| Situation | Choose | Handle with |
|---|---|---|
| A quantity may overflow | `Result[i32, Overflow]` | `try` in a compatible function, or `match` |
| A divisor might be zero | `Result[i32, Arithmetic]` | `try` or `match` |
| An element might be missing | `Option[T]` | `match` with `some(value)` and `none()` |
| An index is already proved valid | `a[i]` | Direct read, with a compile-time diagnostic if the proof fails |

## 🔢 Checked arithmetic

[checked.spy](../../examples/checked.spy) computes `(x + 2) / divisor`. Both operations may fail, so the function declares `Error` and propagates the original category.

```python
def calculate(x: i32, divisor: i32) -> Result[i32, Error]:
    let total = try checked_add(x, 2)
    return ok(try checked_div(total, divisor))

def main() -> i32:
    match calculate(82, 2):
        case ok(answer):
            return answer
        case err(problem):
            if problem == Overflow:
                return 1
            return 2
```

```bash
cargo build --release --locked
SPY=./target/release/spy
"$SPY" check examples/checked.spy
"$SPY" build examples/checked.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

Try `calculate(2147483647, 0)` in a copy. The addition fails first and the program returns 1. With `calculate(82, 0)` the addition succeeds, division fails and the program returns 2. These exit statuses are choices made by `main`.

| Operation on two `i32` values | Success | Error |
|---|---|---|
| `checked_add(a, b)` | Sum | `Overflow` if outside `i32` |
| `checked_sub(a, b)` | Difference | `Overflow` if outside `i32` |
| `checked_mul(a, b)` | Product | `Overflow` if outside `i32` |
| `checked_div(a, b)` | Quotient truncated toward zero | `Arithmetic` for zero divisor or `-2147483648` divided by `-1` |
| `checked_rem(a, b)` | Remainder with the dividend's sign, or zero | `Arithmetic` for either forbidden division pair |

Ordinary `+`, `-` and `*` still require compile-time proof that the operation fits. The Rust preview provides division and remainder through the two checked functions above.

## 🔍 Safe array access

[lookup.spy](../../examples/lookup.spy) accepts any signed index. A negative or one-past-end index produces `none()`. Index zero on an empty array also produces `none()`. An element containing zero or `False` is still present.

```python
def lookup(index: i32) -> Option[i32]:
    let data = [7, 42, 9]
    return get(view(data), index)

def main() -> i32:
    match lookup(1):
        case none():
            return 0
        case some(value):
            return value
```

`get(a, i)` accepts a named array, shared view or exclusive edit. The inline form `get(view(a), i)` borrows for the read. Access through an owner with an active exclusive edit is rejected. For a slice `s`, the read checks `len(s)` before using its offset. No element is read when the check fails. Direct writes and slice construction still require proven bounds.

## 🚦 Construct, propagate or handle

- `some(42)` infers `Option[i32]`. For an empty value supply context, for example `let item: Option[bool] = none()`.
- `ok(value)` and `err(reason)` use the declared return type, a parameter, an annotated binding or the type of an assignment target. For example, `let r: Result[i32, i32] = err(7)` stores a custom integer error.
- `try expr` evaluates its operand once. Success yields the payload. Failure returns immediately from the enclosing function. The error types must match, or the function can widen `Overflow`, `Arithmetic`, `Bounds`, `AllocError` or `IoError` into `Error`. A custom `i32` or `bool` error requires the identical type. `try` cannot unwrap an `Option`.
- An explicit `return err(Bounds)` can also widen the category into a declared `Error` result. See [collections](collections.md) for fallible owner bindings and their cleanup requirements.
- `match` is a statement. It evaluates its subject once and requires exactly one case for each variant. Either order works. Payload bindings are immutable and local to the case. Use `err(_)` or `some(_)` to discard a payload explicitly. The absent case is `none()`.
- A `Result` must be matched, propagated, returned or passed to a function that handles it. Copying into another binding transfers that obligation. Overwriting or dropping an unhandled result is a compile error, including on early exits. Option values may be unused.

Run `./target/release/spy check examples/unhandled.spy --json` to see the intentional line 3 error. Even a calculation known to fit has a `Result` type when requested through `checked_add`.

## Preview limits

Success and presence payloads support the seven [collection cell types](generic-collections.md). The same guide describes dedicated factory returns for linear owners. Error payloads may also be `Overflow`, `Arithmetic`, `Bounds`, `AllocError`, [`IoError`](standard-library.md) or `Error`. Tagged values work in local variables, calls and returns. See [user-defined enums](data-and-modules.md) for custom variants. Arrays of tagged values and nested tags remain future work. See [ownership](ownership.md) for allocation failure and borrowed view returns. The entry point remains `def main() -> i32`. These operations require no heap allocation or exception runtime.

[Arrays and loops](arrays-and-loops.md) · [Compiler internals](../developer/rust-compiler.md) · [Example catalog](../../examples/README.md)
