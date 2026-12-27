# 🧱 Structs, enums, generics and modules

Use the Rust `spy` compiler for this guide. Start in the repository root on x86-64 Linux or WSL Ubuntu.

```bash
cargo build --release --locked
spy=./target/release/spy
"$spy" check examples/modules/main.spy --deny-alloc
"$spy" build examples/modules/main.spy
status=0
./build/x86_64/direct/program || status=$?
echo "$status"  # 42
```

The [entry file](../../examples/modules/main.spy) imports a [sensor library](../../examples/modules/lib/readings.spy), changes a copy of a point and handles every possible reading. The program needs no heap allocation. The answer is the process exit status.

## 📦 Split a program into modules

```text
examples/modules/
├── main.spy
└── lib/
    └── readings.spy
```

```spy
import lib.readings as sensor
from lib.readings import select as pick

def main() -> i32 effects():
    let original = sensor.Point(1, 0)
    var point = original
    point.y = pick(True, 42, 7)
    match sensor.measure(point):
        case sensor.Reading.Missing:
            return 1
        case sensor.Reading.Found(value):
            if pick(False, False, True):
                return value
            return 2
        case sensor.Reading.Active(_):
            return 3
```

- `import lib.readings` binds `readings`. Adding `as sensor` changes the local module name. `from lib.readings import select as pick` binds just the function. The two imports share a single definition.
- Imports come before definitions. Each dotted path starts from the entry file’s parent. Use `--source-dir DIR` when the common root is higher. The entry file must also be under that root. Imported files use the same root.
- Only `pub` definitions are visible to importers. Public functions must declare effects and cannot expose private types. Public types expose their fields and variants. The helper `sample` is private, so calling `sensor.sample(point)` is an error.
- Keep `main` in the entry file. Import cycles, duplicate names, file aliases and paths outside the source directory are rejected. Imports do not run initialization code or fetch packages.

## 🧩 Copy a value or change a field

```spy
pub struct Point:
    x: i32
    y: i32

def main() -> i32:
    let start = Point(21, 21)
    var copy = start
    copy.x = 0
    return start.x + start.y
```

`Point(21, 21)` supplies fields in declaration order. Reading a field uses `value.field`. Only `var` permits updates. Changes to `copy` leave `start` intact, so this returns 42. Structs with identical fields but different names are distinct types.

The preview supports one to four fields. Ordinary value fields are `i32` or `bool`. A copyable record can cross a function boundary by value. Like a view, it consumes two of the six available argument words. Arithmetic still needs a range proof. For unrestricted coordinates received from a caller, use [checked arithmetic](typed-errors.md).

## 🚦 Handle every enum variant

The library declares three shapes of reading.

```spy
pub enum Reading:
    Missing
    Found(i32)
    Active(bool)
```

| Construct a value | Match a value |
|---|---|
| `Reading.Missing()` | `case Reading.Missing:` |
| `Reading.Found(42)` | `case Reading.Found(n):` |
| `Reading.Active(True)` | `case Reading.Active(flag):` |

A variant has zero or one payload. [Nested copyable values](standard-library.md) must fit within four cells including the tag. The payload name is local to the arm. `case Reading.Active(_):` ignores that variant’s value. `case _:` covers all remaining variants and must come last. Missing, repeated, unreachable and incorrectly typed patterns fail before native code generation. `Option` and `Result` retain their [existing syntax](typed-errors.md).

## 🧬 Infer type arguments

```spy
pub def select[T: Copy](flag: bool, a: T, b: T) -> T effects():
    if flag:
        return a
    return b
```

`select(True, 42, 7)` selects the integer body. `select(False, False, True)` selects the boolean body. Mixing the two types for `a` and `b` is an error. Type arguments on calls are inferred.

[generics.spy](../../examples/generics.spy) combines a generic record, enum and function.

```spy
struct Pair[T: Copy]:
    left: T
    right: T

enum Choice[T: Copy]:
    Empty
    Item(T)

def last[T: Copy](p: Pair[T]) -> Choice[T]:
    return Choice.Item(p.right)

```

In a function, `let numbers = Pair(10, 42)` infers `Pair[i32]`. A constructor with no payload may need context, as in `let empty: Choice[bool] = Choice.Empty()`. An annotation also catches mismatched construction.

The preview supports one or two type parameters. The base domain is `i32` and `bool`. A single bare parameter also accepts [additional scalar types and strings](standard-library.md). `[T]` and `[T: Copy]` select the same domain. The compiler checks every base combination, including unused ones. Additional scalar instances are lowered when called. A body using `x + 0` for an unrestricted `T` fails because `bool` has no addition. Generic functions can take and return scalar values and copyable structs or enums such as `Pair[T]`. Nested records and generic `Option[T]` and `Result` signatures are supported within the [current limits](standard-library.md). Functions over [generic collection owners](generic-collections.md) also support the seven cell types and move-only calls. Arbitrary substitutions and user-defined traits are future work.

## 🔐 Move a record that owns a buffer

[packet.spy](../../examples/packet.spy) keeps a count beside a linear buffer.

```spy
struct Packet:
    count: i32
    data: Buffer[i32]

def work(a: Allocator) -> Result[i32, AllocError] effects(alloc, free):
    var buffer = try buffer_zeroed(a, 2)
    buffer[1] = 42
    let packet = Packet(2, move buffer)
    let next = move packet
    let count = next.count
    let payload = move next.data
    defer release(move payload)
    if count == 2:
        return ok(payload[1])
    return ok(0)

```

An owning struct is a local `let` binding. Construct it with `move` for each `Buffer[i32]` field. A whole-record move transfers each owner. Reading `packet.count` after the move is rejected. Extract a buffer with `move next.data` before indexing or borrowing it. You can also call `release(move next.data)` directly.

After moving one field, the remaining buffers must still be transferred or released. Read scalar metadata before the first partial move. Storing an [arena](regions-and-effects.md) child in a field keeps the original arena dependency. Reset remains illegal until every child has been released. Owning structs cannot currently be generic, passed or returned as a whole. Move the relevant fields across a call individually.

## 🔗 Return a view with multiple possible sources

```spy
def choose(flag: bool, left: view[i32], right: view[i32]) -> view[i32] borrows(left, right) effects():
    if flag:
        return left
    return right
```

In [origins.spy](../../examples/origins.spy), `choose` can return either input. Both arrays must remain valid until the last use of the returned view. Moving `b[0] = 0` above `let saved = get(selected, 0)` is rejected. Keeping it below the lookup works because `saved` holds a copied integer in an `Option`.

A single borrowed input is inferred. With several borrowed inputs, list the permitted origins after the result type and before `effects`. A narrower `borrows(left)` is legal only when every returned view derives from `left`. A declaration cannot make a local array outlive its function.

## 🔎 Inspect the checked program

```bash
"$spy" explain examples/modules/main.spy --function lib.readings.select
"$spy" explain examples/modules/main.spy --function 'lib.readings.select[i32]' --json
"$spy" explain examples/origins.spy --function choose --json
"$spy" ir examples/packet.spy --json
```

Use the original module path in `--function`, even if the caller uses an alias. The first command shows both specializations. JSON includes each function’s source file, native symbol and borrowed origins. The revision covers imported files as well as the entry. See [compiler details](../developer/data-and-modules.md).
