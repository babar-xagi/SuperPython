# 🧩 Generic collections and ownership transfer

The Rust preview lets a function take responsibility for a collection or file. Read `move` at the call site to see where cleanup responsibility changes. Read the allocator argument to see where collection storage comes from.

## ⚡ Run the examples

Use Linux x86-64 or Ubuntu under WSL with stable Rust, GCC and GNU binutils. Start at the repository root.

```bash
cargo build --release --locked
spy=./target/release/spy
"$spy" check examples/generic_collections.spy
"$spy" explain examples/region_collections.spy --function work
"$spy" build examples/generic_collections.spy --backend opt
status=0
./build/x86_64/opt/program || status=$?
echo "$status"  # 42
```

| Program | What it demonstrates |
|---|---|
| [generic_collections.spy](../../examples/generic_collections.spy) | A fallible factory, a generic transfer and a generic lookup on `HashMap[bool, u32]` |
| [region_collections.spy](../../examples/region_collections.spy) | One custom placement policy shared by a vector, a map and an owned string |
| [transfer.spy](../../examples/transfer.spy) | A function creates a `Writer` and another closes it on both outcomes. Run the binary in a fresh directory. It creates `transfer.txt` exclusively |

## 🧬 Pick the types

`Vec[T]` stores one type. `HashMap[K, V]` selects its key and value types independently. Choose any of `bool`, `i8`, `u8`, `i16`, `u16`, `i32` and `u32`. The same types work as `Option` and scalar `Result` success payloads. Indices, lengths and capacities remain `i32`.

```spy
var flags: Vec[bool] = try vec.new(heap, 8)
var scores = try map.new[u8, i16](heap, 4)
```

Use an explicit constructor type in a direct `match`. With neither a binding annotation nor constructor types, `vec.new` and `map.new` keep the original `i32` defaults. An integer literal is checked in the requested type. A typed variable retains its type. For example, a `u8` key accepts literal `255` and rejects `256`, `-1` and an `i32` variable.

Here is a complete program that transfers the vector to a function. A failed push leaves the caller responsible for release. On success, `take_last` takes over.

```spy
import std.vec

def take_last[T](items: Vec[T]) -> Option[T] effects(free):
    defer release(move items)
    return vec.pop(items)

def main() -> i32:
    match vec.new[u8](system_allocator(), 1):
        case err(_):
            return 1
        case ok(empty):
            var values = move empty
            match vec.push(values, 42):
                case err(_):
                    release(move values)
                    return 2
                case ok(_):
                    pass
            match take_last(move values):
                case some(n):
                    if n == 42:
                        return 42
                    return 3
                case none():
                    return 4
```

## 🔑 Who cleans up?

| Form | Rule |
|---|---|
| `consume(move data)` | The callee owns the system-backed collection. An owned collection parameter grants exclusive mutation rights |
| `return move data` | An infallible function returns its owner. Bind the returned value before use |
| `return ok(move data)` | A concrete factory returns `Result[Vec[u8], AllocError]`, `Result[HashMap[K, V], AllocError]` with concrete types, or `Result[String, AllocError]` |
| `return err(AllocError)` | The factory has no outgoing owner. Any acquired resources still need cleanup |
| `Reader` and `Writer` | Preserve the file mode in parameters and returns. Fallible acquisition uses `IoError`. `File` remains a local annotation for either mode |
| `defer release(move data)` | The current scope reserves cleanup. A later move into another function or a return is rejected |

An owner factory must be consumed by `try` or a two-arm `match`. The specialized result has one error category. Generic functions can transfer owners directly and return scalar tags. Factories returning a tagged owner currently require concrete signatures.

Arguments evaluate left to right. In `consume(move v, try checked_add(x, y))`, failure could strand the first owner before the callee starts. Compute and handle the fallible argument before moving `v`. A call such as `vec.push(v, discard(move v))` also fails because the receiver would be dead when the push runs.

## 🏗️ Choose an allocator

| Allocator supplied to `new` | Backing storage | Growth and release |
|---|---|---|
| `system_allocator(limit)` | Header and optional payload mappings | Growth replaces the payload. Release unmaps the storage |
| `arena(edit(array))` | Stack header and words from a borrowed `i32` array | Growth takes a fresh extent. Old extents remain in the arena until reset or release |
| `arena(move buffer)` | Stack header and words from an owned buffer | The arena owns the mapping. Child release ends ownership only |
| `custom_allocator(backing, place)` | Either arena backing with a checked placement function | Placement receives used words, total words and requested words. The compiler checks the policy's effect contract |

An arena vector consumes one 32-bit word per capacity unit, including `bool` and `u8`. A map consumes three words per slot. Strings round byte capacity up to whole words. In [the region example](../../examples/region_collections.spy) the first word is padding. A one-element vector grows to three, two map entries need six words and a four-byte string needs one. The cursor reaches `1 + 1 + 3 + 6 + 1 = 12`.

`reserve(owner, minimum)` keeps the original allocator. A request covered by current capacity leaves the cursor unchanged. A rejected placement, insufficient space or size overflow returns `AllocError` and preserves the previous collection. A live view blocks mutation and growth. You can move a region owner within its function. Releasing or resetting the pool while a child remains live fails, as does moving that child across a function boundary. Pass a supported shared view when another function only needs to read the elements.

Both system requests and arena suballocations carry `alloc`. Growth also carries `free` because it retires the old active extent. `--deny-alloc` rejects arena requests even when all bytes come from an inline array.

## 📚 More bounded operations

These operations never allocate. See the [base API](collections.md) for insertion, growth, lookup and I/O.

| Call | Semantics |
|---|---|
| `vec.contains(v, value)` | Linear equality search, returning `bool` |
| `vec.reverse(v)` | Reverses elements in place, returning `unit` |
| `vec.remove(v, index)` | Returns `Option[T]`. Shifts later elements left on success |
| `map.contains_key(m, key)` | Tests membership without extracting a value |
| `map.value_at(m, slot)` | Physical slot lookup returning `Option[V]` |
| `for value in map.values(m)` | Visits each live entry's copied value in unspecified slot order, including duplicates |
| `string.starts_with(s, prefix)` | Tests a static UTF-8 prefix by bytes |
| `vec.clear(v)`, `map.clear(m)`, `string.clear(s)` | Remove logical contents, retain capacity and return `unit`. Clearing does not securely erase bytes |

`vec.items` yields `T` and `map.keys` yields `K`. Shared `vec.view` currently supports `Vec[i32]` and `Vec[bool]`. Use iteration or `vec.get` for the other widths. Arbitrary structs, floating-point values, 64-bit integers, strings as elements, nested owners and mutable iterators remain outside this preview.

[Compiler implementation](../developer/generic-collections.md) · [Regions and effects](regions-and-effects.md) · [User guide](README.md)
