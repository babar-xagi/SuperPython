# 🐍 Text, numbers and Linux I/O

Build the Rust preview on x86-64 Linux or WSL Ubuntu with Cargo, GNU binutils and GCC. The standard modules ship with the compiler. Imports require no network access. These commands use the repository root.

```bash
cargo build --release --locked
spy=./target/release/spy
"$spy" check examples/hello.spy --deny-alloc
"$spy" build examples/hello.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"
```

The [hello program](../../examples/hello.spy) prints `🐍 SPython #7` and exits with 42. Add `--backend opt` to the build and run `./build/x86_64/opt/program` for the optimized version.

## 🧵 Strings and slices

```spy
import std.io
import std.text

def greet(name: str) -> Result[i32, Error] effects(io, block):
    let part = try text.slice(name, 0, 4)
    let n = try io.write(part)
    if n == 4:
        let line = try io.write(" SPython #7\n")
        if line == 12:
            return ok(42)
    return ok(2)

def main() -> i32 effects(io, block):
    match greet("🐍!"):
        case ok(n):
            return n
        case err(_):
            return 1
```

A `str` is an immutable slice of static UTF-8 storage. Copying it copies its descriptor. No heap buffer is created. `len("🐍!")` is 5 because the snake occupies four bytes. Positions and lengths in this preview use `i32`. There is no direct text indexing.

Double quotes delimit a single-line literal. Inside it, `#` is ordinary text. Supported escapes are `\\`, `\"`, `\n`, `\r`, `\t`, `\0` and `\u{1f40d}`. Unicode escapes accept one to six hexadecimal digits and must name a Unicode scalar. Embedded zero bytes count towards the length.

| Operation after `import std.text` | Behavior |
|---|---|
| `text.equal(a, b)` | Compares UTF-8 bytes, with no Unicode normalization |
| `text.byte_at(s, i)` | Returns `Option[i32]` containing a byte from 0 to 255 or `none()` outside the string |
| `text.slice(s, lo, hi)` | Returns the half-open byte interval or `Bounds`. Both ends must be UTF-8 boundaries |

Use `match` directly on `text.slice` or use `try` in a function returning a compatible `Result`. The preview supports these two forms for the string result. It cannot store a general `Result[str, Bounds]`. For example, `text.slice("🐍!", 0, 2)` selects half a character and enters the error arm. An empty slice at a valid boundary succeeds.

## 📥 Console and file operations

All operations below have the effects `io` and `block` and return `Result[i32, IoError]`. The integer is the **actual byte count**. A short count is possible. A successful read of zero bytes can indicate EOF or an empty destination. Handle errors using `match` or propagate with `try` into `IoError` or `Error`.

| Module | Operation | Behavior |
|---|---|---|
| `std.io` | `io.write(s)` | Write the selected `str` bytes to stdout |
| `std.io` | `io.write_i32(n)` | Write decimal digits, including a sign if needed |
| `std.io` | `io.read(edit(data))` | Read stdin into caller-provided cells |
| `std.io` | `io.write_bytes(view(data), count)` | Write the first `count` byte values to stdout |
| `std.fs` | `fs.read(path, edit(data))` | Open for reading, perform one read from the start and close |
| `std.fs` | `fs.write_new(path, s)` | Create a new file, write text once and close. An existing path fails |

Neither output function adds a newline. Include `\n` when needed. The byte APIs use one `i32` cell per byte. Reads fill at most 4,096 cells and leave the tail untouched. `write_bytes` rejects negative lengths, counts exceeding the view or 4,096 bytes, and values outside 0 through 255. Incoming bytes may contain invalid UTF-8. They remain raw bytes.

[echo.spy](../../examples/echo.spy) reads up to eight bytes and writes exactly the prefix read. Its exit status is the number of bytes written.

```bash
"$spy" build examples/echo.spy
status=0
printf 'abc\n' | ./build/x86_64/direct/program || status=$?
echo "$status"  # 4
```

### 📂 Run the file example in a fresh directory

[files.spy](../../examples/files.spy) writes `hello\n`, reads the file and echoes its contents. The following commands keep the example file in a new temporary directory.

```bash
"$spy" build examples/files.spy
program="$PWD/build/x86_64/direct/program"
demo=$(mktemp -d)
status=0
(cd "$demo" && "$program") || status=$?
echo "$status"  # 42
cat "$demo/message.txt"
```

Paths are interpreted by Linux relative to the running process unless absolute. Filesystem access uses the program’s permissions. Paths must contain 1 to 4,095 bytes with no embedded NUL. New files request mode `0600` subject to the process umask. A second run in the same directory returns 1 and leaves the file intact. A failed or partial write can leave a newly created file behind. `fs.read` opens a fresh descriptor each time. Use [persistent handles](collections.md) for sequential access and dynamic string writes. Seeking, append mode and automatic retries are future work.

`check` and `explain` never run the application. `--deny-alloc` still allows these calls. They use bounded stack storage and operating system resources. Use `effects()` to exclude both I/O and allocation. Deferred cleanup may not call potentially blocking functions.

## 🔢 Numeric types

| Types | Preview semantics |
|---|---|
| `i8`, `i16`, `i32`, `i64`, `isize` | Signed integer domains. `isize` is 64-bit on both targets |
| `u8`, `u16`, `u32`, `u64`, `usize` | Unsigned integer domains. `usize` is 64-bit on both targets |
| `f32`, `f64` | Binary32 and binary64 arithmetic with ordered comparisons and IEEE special values |

An annotation, parameter, result or typed operand can constrain a literal. Unconstrained integers default to `i32` and decimals to `f64`. Use `2.0` for a float, with a decimal point and digits on both sides. An optional exponent follows, as in `1.25e1`. Bound variables never change width or signedness implicitly.

The compiler must establish that integer `+`, `-` and `*` fit their type. For example, `let x: u8 = 255` followed by `let y = x + 1` fails. Narrow the input with a guard before the operation. Floating-point `/` is supported. NaN compares unequal even to itself. See [numbers.spy](../../examples/numbers.spy).

The extra numeric types currently work as individual locals, parameters and results. Arrays and views retain their earlier domains. [Collections and standard success payloads](generic-collections.md) also support signed and unsigned 8-bit and 16-bit numbers and `u32`. Integer range contracts and named `checked_*` helpers currently target `i32`. No implicit numeric casts are inserted.

## 🧬 Nested data and generic calls

- [nested.spy](../../examples/nested.spy) packs a generic pair into a sample and the sample into an enum. Reading `sample.point.y` and updating `copy.point.y` use checked field paths. The layout has four cells including the tag. Nested owners, recursive layouts and larger layouts are rejected.
- [select.spy](../../examples/select.spy) uses a single type parameter as a complete value. This form also accepts the new numeric types and `str`. Generic functions can consume or produce `Option[T]` or `Result[T, E]` with the existing scalar payload restrictions. Generic inline data types retain the `i32` and `bool` domain. [Collection signatures](generic-collections.md) support two independent cell types.

## 🔎 Inspect the result

```bash
"$spy" explain examples/hello.spy --function greet --json
"$spy" explain examples/select.spy --function 'select[u64]'
"$spy" check examples/hidden.spy --json --context  # intentional failure
```

A human-readable diagnostic includes the relevant line and a caret. `--json --context` adds the source line, a one-based caret column and a zero-based UTF-8 byte offset when a source snapshot is available. The normal `column` is one-based and measured in bytes. Wide glyphs can occupy more than one terminal cell. Use the byte offset for editor integrations.

Read the [compiler notes](../developer/standard-library.md) for representation, runtime boundaries and test coverage.
