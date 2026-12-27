# SPython language specification and compiler architecture

**Edition 1 · Design baseline 1.0 · Source extension `.spy` · Compiler `spy`**

This is the language contract for the Rust compiler. It fixes the language rules, the order in which to implement them and the evidence required to claim support. The Python reference implements P0. The [Rust compiler](developer/rust-compiler.md) also supports [checked control flow and local arrays](user/arrays-and-loops.md) and [typed errors](user/typed-errors.md). Full Core and later profiles remain design targets.

> **SPython ka bunyadi usool** — Developer code aur function ki signature dekh kar samajh sake ke memory kahan se aayegi, uska owner kaun hoga, execution kahan branch karegi aur kya fail ho sakta hai. Compiler har safety claim ka saboot ya uski had dikhaye. Kisi cheez ko sirf is liye verified na kahein ke program compile ho gaya.
>
> [Five questions for every function](#five-questions-for-every-function) · [Problems the language should solve](#problems-the-language-should-solve) · [Worked example](#following-a-buffer-through-every-exit) · [Acceptance tests](#visibility-tests)

## Contents

| Part | What it settles |
|---|---|
| [01. Scope](#01-scope) | Edition boundaries, guarantees, current support |
| [02. First programs](#02-first-programs) | A runnable scalar example and the planned systems syntax |
| [03. Source text](#03-source-text) | Tokens, indentation, names, literals |
| [04. Grammar](#04-grammar) | Concrete syntax, precedence and evaluation |
| [05. Modules](#05-modules) | Imports, visibility, entry points and builds |
| [06. Types](#06-types) | Static typing, inference, generics, records and variants |
| [07. Values and layout](#07-values-and-layout) | Arithmetic, bounds, strings, ABI and storage |
| [08. Memory](#08-memory) | Ownership, lifetimes, root inference, arenas and release |
| [09. Control and effects](#09-control-and-effects) | Branches, loops, errors, cleanup and allocation visibility |
| [10. Verification](#10-verification) | Required checks, contracts and optional proofs |
| [11. Concurrency](#11-concurrency) | Tasks, synchronization, cancellation and progress |
| [12. Devices](#12-devices) | CUDA kernels, shape validation and device lifetimes |
| [13. System interfaces](#13-system-interfaces) | Unsafe boundaries, C interoperability and library contracts |
| [14. Compiler](#14-compiler) | Rust implementation boundaries, intermediate forms and backends |
| [15. Incremental builds](#15-incremental-builds) | Dependency tracking, cross-compilation and benchmarks |
| [16. Tooling](#16-tooling) | CLI, diagnostics and agent workflows |
| [17. Conformance](#17-conformance) | Acceptance tests, implementation order and self-hosting |

## 01 Scope

SPython is a statically typed general-purpose language for native applications, systems components and numerical workloads. Indentation is significant. The runtime has no required tracing garbage collector, interpreter, Python object system or language-wide scheduler. A scalar executable needs only its entry shim and the target's exit mechanism.

**How to read this document.** “Must” defines a conformance requirement. “May” permits a choice. Compiler architecture sections specify the initial engineering design. A future implementation may change its internals while preserving observable behavior. The language rules below take precedence over earlier sketches in [DESIGN.md](developer/design-notes.md). The [preview README](../README.md) remains the authority for commands that work today.

| Profile | Required capabilities | State in this workspace |
|---|---|---|
| **P0 · Preview** | Single file, signed 32-bit arithmetic, booleans, typed locals, calls, terminal branches, literal range contracts | Implemented subset. See [frontend.py](../compiler/frontend.py) and [tests](../tests/test_compiler.py) |
| **Rust preview beyond P0** | Mutable locals, branches, range and while loops, fixed arrays and local slices | [Native tests](../tests/native.rs). Uses `i32` indices and proof-required slicing pending `usize` and fallible borrowed slices |
| **Rust typed errors** | Scalar `Result` and `Option`, `match`, `try`, checked arithmetic and `get` | [Backend and rejection tests](../tests/native/tagged.rs). Standard categories currently include `Overflow`, `Arithmetic`, `Bounds`, `AllocError` and `IoError` |
| **Rust generic owners** | Seven cell types, mode-preserving file transfers, owner-returning functions, arena and custom placement | [Syntax and restrictions](user/generic-collections.md) and [tests](../tests/native/generic_collections.rs) |
| **Rust collections preview** | Vectors and maps, dynamic strings, borrowed iteration, persistent files and checked growth | [Current API](user/collections.md) and [tests](../tests/native/collections.rs) |
| **Rust standard library preview** | Scalar widths, UTF-8 literals, nested records and Linux transfers | [Supported operations](user/standard-library.md) and [tests](../tests/native/standard.rs) |
| **Rust data and modules preview** | Local imports, structs, enums, scalar generic specialization, buffer fields and explicit return origins | [Working syntax](user/data-and-modules.md) and [tests](../tests/native/data.rs) |
| **Rust regions and effects preview** | Local generations, checked custom placement, effect contracts, hidden allocation detection and `spy explain` | [Working syntax](user/regions-and-effects.md) and [tests](../tests/native/regions.rs) |
| **Rust ownership preview** | Buffer transfers, explicit allocation, last-use loans, borrowed functions and `defer` | [Implemented subset](user/ownership.md) and [tests](../tests/native/memory.rs) |
| **Core** | Full host grammar below, static typing, aggregates, loops, results, moves, loans, effects, explicit allocation and modules | Edition 1 target |
| **System** | Core plus explicit C boundaries and trusted memory primitives | Optional target profile |
| **Tasks** | Scoped concurrency with an externally supplied execution budget | Optional library and compiler profile |
| **Device** | Statically checked kernel subset and CUDA host bindings | Optional profile, initially NVIDIA only |
| **Proof** | Separate checkable evidence for additional specified properties | Optional toolchain profile |

A compiler must report supported profiles. Unsupported constructs are errors. A release build cannot quietly disable an obligation to gain speed. A compiler may reject safe programs outside the supported proof rules. Acceptance of the required examples in section 17 is mandatory for the corresponding profile.

### Five questions for every function

**A developer must be able to review a call without reading the entire dependency tree.** The source and the resolved signature must show what a call may do. The compiler must explain which obligations it checked, which assumptions it used and what remains a runtime decision. This rule applies to standard-library functions, generic instances, generated code and foreign wrappers as well as application code.

| Question | What a reader must be able to find | What the compiler must account for |
|---|---|---|
| **1. Where does memory come from?** | Inline data, an explicit allocator, a region, a task pool or device storage. Identify which argument supplies the resource | Include transitive allocation and release, possible growth, storage dependencies and the scope of any size bound. Mark unknown sizes explicitly |
| **2. Who owns it now?** | The owner, any shared or exclusive loans, transfers, the last permitted use and who must release it | Track roots, moves, outstanding tasks and completion events on every exit, including failed calls |
| **3. Where can execution go?** | Branches, short-circuit expressions, early returns, deferred calls, loops, waits and suspension points | Associate each semantic exit and cleanup with its source. Show transitive blocking or suspension effects at calls |
| **4. What can fail?** | The error type, its origin and whether this function handles it, forwards it or cannot recover | Follow each error through matches and propagation. Distinguish ordinary failure from rejected source, process termination and external faults |
| **5. What was established?** | The precise property, such as a valid index or exactly one release on every normal exit | Report the evidence, applicable path, target and assumptions. Separate static results from runtime checks, external trust and unrequested proofs |

These questions concern **source-level behavior**. A caller can see that storage comes from allocator `a` without knowing which physical page it uses. A conditional allocation is a possibility, not a promise that every call allocates. A branch introduced by instruction selection is different from an early return a caller must handle. A compiler may choose registers, spill slots and equivalent instructions without exposing those details as source operations.

**Rule for adding a feature.** A proposal must answer all five questions for a successful call and for each distinct failure or cancellation path. If a feature can acquire storage, transfer ownership, invoke user code, block or fail invisibly, its interface must change before it enters safe Core. Document irreducible uncertainty at the boundary.

### Problems the language should solve

The comparisons below identify situations a developer can encounter. A language may already address some of these problems through a particular API, library or tool. SPython's goal is to make the protections work together under the same rules.

| Developer problem and familiar context | SPython decision | What would demonstrate improvement |
|---|---|---|
| A Python-like expression can invoke user-defined arithmetic, allocate or fail depending on runtime types | Resolve ordinary scalar operators statically. Require named functions for other behavior | Inspect `a + b` and find one numeric type and its overflow rule. Reject mixed numeric variables without conversion |
| A C or Zig buffer can be accessed through a stale alias after explicit release | Preserve the allocator choice and track every loan through release | Reject a release followed by a read through an old view. Point to the owner, loan and conflicting use |
| A Rust-style API with several input references can make the origin of a returned view hard to read | Infer one eligible input and require `borrows(left, right)` when both are possible | Show both possible roots at the caller. Reject an escaping local even with a written annotation |
| A small slice can retain a large backing allocation in a managed runtime such as Go | Show the backing owner and retained capacity when known. Require an allocating call to detach a copy | A 16-byte view of a 1 MiB buffer still names the 1 MiB owner. It cannot silently extend that owner's lifetime |
| Growth can relocate elements, while stable-address designs such as Goose still need rules for shrinking and mutation | Separate fixed-capacity insertion from possible reallocation. Preserve exclusive writes even for stable addresses | Reject growth that invalidates a live loan. Reject two overlapping writers even if storage cannot move |
| A convenience helper can start allocating after a dependency update | Include transitive effects in the signature and incremental dependency graph | An allocation added two calls below `effects()` must invalidate the relevant checks and fail with the call chain |
| A tiny edit in a large native project can trigger expensive compilation and linking | Separate interface, body, proof and code-generation dependencies | Compare a private edit and an API change with a clean build. Time both and check equivalent results |
| A valid Go-style concurrent program can still share mutable data incorrectly | Scope tasks, track disjoint ranges and require explicit completion | Reject overlapping task writes and release before join. Permit verified disjoint partitions |
| Python, C++ and CUDA bindings can obscure which transfer is pending or which operation failed | Make transfers, stream submission and completion separate typed operations | Reject early reuse. Distinguish input validation, submission errors and asynchronous execution failure |
| A Fire-style contract can be true while the algorithm is wrong | Show the exact verified proposition and a test that distinguishes it from the intended behavior | The deliberately weak contract example in section 10 must remain visible in the conformance suite |
| A proof about a Lean term or Rattle-style intermediate program can be mistaken for a guarantee about deployed bytes | Name the verification layer and its trusted boundaries | A checked source property must never acquire a machine-code proof label merely by switching backends |
| AI-generated patches can make tests pass by relaxing requirements | Show signature, effect, lifetime and contract changes in review output | Highlight a weaker guarantee or stricter input requirement even if the modified program passes its own tests |

### Safety statement

Assuming correct compiler translation, valid external contracts, correct trusted runtime primitives and the specified target, well-typed safe Core code must prevent access outside live initialized storage, use after release, double release, dangling views, conflicting mutable accesses and data races. Ordinary integer operators must not silently overflow.

This is a design obligation. The preview contains no general ownership checker. The language cannot promise termination, absence of deadlocks, sufficient stack or device memory, flawless foreign libraries, correct requirements or faster execution than every alternative. Resource exhaustion and platform failure have explicit limits below.

### Decisions that keep the design coherent

| Design tension | Edition 1 decision |
|---|---|
| Simple syntax and predictable types | Infer local types. Require every function parameter and result type |
| Stable storage and writable aliases | Allow multiple readers or one writer. Address stability alone grants no extra permission |
| Allocation control and convenience | Pass an allocator or region explicitly. Allocation and release must appear in the effect summary |
| Safety and build speed | Run mandatory checks in every mode. Cache results by dependency. Keep optional theorem search separate |
| Transparent control flow and cleanup | Allow visible `try`, `defer`, short-circuit logic and explicit calls. Forbid implicit user destructors and exceptions |
| General purpose and low-level access | Keep unsafe operations in the System profile with explicit signatures and audited wrappers |
| Fast edits and optimized output | Share checked intermediate code, then select direct or optimizing code generation |

## 02 First programs

### Runnable today · P0

This is the complete [answer.spy](../examples/answer.spy) fixture.

```spy
def double(x: i32) -> i32:
    requires(x >= 0)
    requires(x <= 100)
    ensures(result >= 0)
    ensures(result <= 200)
    return x * 2

def delta(x: i32) -> i32:
    if x < 0:
        return x + 1
    else:
        return x - 1

def main() -> i32:
    value: i32 = double(21)
    return delta(value + 1)
```

Run from the repository root on x86-64 Linux with Python and GNU binutils.

```sh
python3 spc.py check examples/answer.spy --json
python3 spc.py build examples/answer.spy
./build/x86_64/direct/program
echo $?
```

The exit status is 42. No line is printed by the program. In a shell that stops on nonzero status, capture the program status explicitly. Linux exposes the low eight bits of the returned integer to the parent shell.

**Trace.** The input 21 lies in [0,100]. The body of `double` must satisfy its promise for the entire domain. Its largest product is 200. The caller can assume only [0,200] for the result. Adding one gives [1,201]. In `delta`, the negative branch excludes the largest signed integer and the other branch excludes the smallest. Both arithmetic operations are safe. The concrete execution takes the second branch with 43.

### Target Core example · requires the future compiler

```spy
def sum(data: view[i32]) -> Result[i32, Overflow]:
    var total: i32 = 0
    for i in 0..len(data):
        total = try checked_add(total, data[i])
    return ok(total)

def work(a: Allocator, n: usize) -> Result[i32, Error] effects(alloc, free):
    let values: Buffer[i32] = try buffer_zeroed(a, n)
    defer release(move values)
    return ok(try sum(view(values)))
```

Here `Error` is the built-in union of standard error categories defined in section 09. The only widening allowed by `try` is the specified injection of a standard error into `Error`. The buffer has an explicit owner. The use of `move` in a deferred release occurs on exit. Both the early error and ordinary return run that release. No allocation happens inside `sum`.

### Following a buffer through every exit

Read `work` above as a resource audit. Its signature authorizes allocation and release. The caller chooses allocator `a`. The request is for `n` initialized 32-bit integers, so the logical payload is `4 × n` bytes if that size is representable. Allocator overhead, alignment rounding and reserved capacity are separate. No unconditional claim about total memory usage follows from this expression.

| Execution path | Ownership and control flow | Observable outcome |
|---|---|---|
| The size is invalid or the allocator refuses the request | The first `try` returns before `values` is initialized. No cleanup has been registered | Allocation error is forwarded. There is no buffer for the caller to release |
| Allocation succeeds and the computation succeeds | `values` owns the buffer. `view(values)` lends read access to `sum`. The loan ends, the return value is prepared and the deferred call consumes the owner | One release, followed by `ok(total)` |
| A fallible computation fails after acquisition | The second `try` prepares an error return. After the loan ends, the same deferred call consumes the owner | One release, followed by the propagated error |

There is a subtle distinction in the third row. **In this exact example the input to `sum` is zero-initialized and never modified.** Adding zero repeatedly cannot overflow. The error path is present in the type of `sum`, but a reachable overflow test needs different data. In a separate test fixture, acquire a mutable two-element buffer, schedule its release, write `2147483647` and `1`, then call `sum`. The expected outcome is `Overflow` and one release. A counting allocator can detect a missed release or a duplicate one.

For the original example, the loop bound justifies each indexed read. Checked addition gives defined failure behavior for arbitrary input. Inferring that this particular call always sums to zero requires reasoning about initialization and contents. The compiler must not claim it proved that stronger fact unless it actually did so.

**Compatibility.** The P0 reference uses a restricted Python AST. Rust parses the common subset independently. It accepts annotated immutable locals and up to six parameters, requires a final return or a returning if/else, and rejects recursive calls. The Rust parser is independent of Python. P0 acceptance of accidental Python spellings outside this specification does not establish Edition 1 syntax.

## 03 Source text

1. A source path must end in lowercase `.spy`. Decode strict UTF-8. Reject a byte order mark, invalid sequences and embedded NUL. Normalize CRLF to LF for tokenization, retain original byte offsets for diagnostics and reject bare CR.
2. Use four ASCII spaces per indentation level. A tab outside a string or comment is invalid. Blank and comment-only lines do not change indentation. The first statement starts in column one.
3. A colon opening a suite must end the logical line. The following nonblank logical line increases indentation by exactly one level. A dedent returns to an earlier level. Emit synthetic dedents at end of file. Empty blocks use `pass`.
4. A physical newline ends a logical line unless parentheses or brackets remain open. Continuation indentation is ignored. Backslash continuation, semicolon separators and one-line suites are excluded.
5. `#` starts a line comment outside a string. `##` directly before a declaration provides documentation with no semantic effect. There are no textual includes, conditional preprocessor directives, user macros, decorators or compile-time source execution.
6. Identifiers match `[A-Za-z_][A-Za-z0-9_]*`. Names are case-sensitive. A standalone underscore is reserved for a discard pattern. Names starting with two underscores are reserved for implementation use. Unicode text is allowed inside strings and comments.
7. The lexer takes the longest valid token. In particular, `0..n` is an integer, a range token and an identifier. A sign belongs to a unary expression. A decimal point in a float requires at least one digit on each side.

### Reserved words

```text
and as break case const continue def defer elif else ensures enum
extern False for from if import in kernel let match move or not
pass pub requires result return struct True try unsafe var while
```

`effects`, `borrows`, `view`, `edit`, `ref` and `mutref` have their special meaning in the positions defined below. Primitive type names, built-in constructors and intrinsics cannot be rebound. No keyword arguments, default arguments, overload sets, implicit receivers, variable argument lists or dynamic attribute lookup exist in Edition 1.

| Token | Accepted forms | Rejected forms |
|---|---|---|
| Integer | `0`, `25`, `1_024`, `0xff`, `0b1010` | `01`, `1__2`, trailing or leading separators, octal shorthand |
| Floating point | `1.0`, `3.25e-2`, `0.0` | `.5`, `1.`, suffix-based type selection |
| Boolean | `True`, `False` | Integer truthiness |
| Text | Double-quoted, single-line UTF-8 | Invalid escapes, raw interpolation or multiline literals |

A digit separator may only occur between two valid digits in the same integer token. Floating literals use decimal digits with optional signed decimal exponent and no separators. String escapes are `\\`, `\"`, `\n`, `\r`, `\t`, `\0` and `\u{H}` with one to six hexadecimal digits representing a Unicode scalar value. Surrogates and values above U+10FFFF are invalid.

## 04 Grammar

The grammar uses EBNF. Quoted punctuation is literal. Square brackets denote an optional production, braces repetition, parentheses grouping and a vertical bar alternatives. `NL`, `INDENT`, `DEDENT` and `EOF` come from the indentation lexer. `ID`, `INT`, `FLOAT` and `TEXT` follow section 03. A `list(X)` is one or more X separated by commas with an optional trailing comma. An unbracketed list such as a module import accepts no trailing comma.

### Declarations

```ebnf
file         = { import_decl }, { declaration }, EOF
path         = ID, { ".", ID }
import_decl  = "import", path, [ "as", ID ], NL
             | "from", path, "import", ID, [ "as", ID ], NL
declaration  = [ "pub" ], ( function | record | variant | constant | foreign | kernel )
type_params  = "[", list(type_param), "]"
type_param   = ID, [ ":", path, { "+", path } ]
type         = path, [ "[", list(type_arg), "]" ]
type_arg     = type | INT
parameter    = ID, ":", type
params       = "(", [ list(parameter) ], ")"
signature    = ID, [ type_params ], params, "->", type,
               [ "borrows", "(", list(ID), ")" ],
               [ "effects", "(", [ list(ID) ], ")" ]
function     = [ "unsafe" ], "def", signature, ":", NL, INDENT,
               { contract }, statement, { statement }, DEDENT
contract     = ( "requires" | "ensures" ), "(", expr, ")", NL
constant     = "const", ID, ":", type, "=", expr, NL
record       = "struct", ID, [ type_params ], ":", NL, INDENT,
               field, { field }, DEDENT
field        = ID, ":", type, NL
variant      = "enum", ID, [ type_params ], ":", NL, INDENT,
               arm, { arm }, DEDENT
arm          = ID, [ "(", type, ")" ], NL
foreign      = "extern", '"C"', "def", signature, NL
kernel       = "kernel", ID, params, ":", suite
```

A type argument that is an integer is legal only for a built-in type expecting a constant size. Type parameters introduce types only. Contracts occur only at the start of ordinary function bodies. The System profile enables `unsafe` and `extern`. The Device profile enables `kernel`.

### Statements and patterns

```ebnf
suite        = NL, INDENT, statement, { statement }, DEDENT
statement    = simple, NL | conditional | loop | selection | "unsafe", ":", suite
simple       = binding | assignment | "return", [ expr ] | "break" | "continue"
             | "pass" | "defer", call | call
binding      = ( "let" | "var" ), ID, [ ":", type ], "=", expr
             | ID, ":", type, "=", expr
assignment   = place, "=", expr
place        = ID, { ".", ID | "[", expr, "]" }
conditional  = "if", expr, ":", suite, { "elif", expr, ":", suite },
               [ "else", ":", suite ]
loop         = "while", expr, ":", suite
             | "for", ID, "in", expr, "..", expr, ":", suite
selection    = "match", expr, ":", NL, INDENT, branch, { branch }, DEDENT
branch       = "case", pattern, ":", suite
pattern      = "_" | "True" | "False" | path, [ "(", ( ID | "_" ), ")" ]
```

### Expressions and precedence

```ebnf
expr         = logical_or
logical_or   = logical_and, { "or", logical_and }
logical_and  = comparison, { "and", comparison }
comparison   = sum, [ ( "==" | "!=" | "<" | "<=" | ">" | ">=" ), sum ]
sum          = product, { ( "+" | "-" ), product }
product      = unary, { ( "*" | "/" | "%" ), unary }
unary        = ( "-" | "not" | "try" ), unary | "move", place | postfix
postfix      = atom, { ".", ID | "[", expr, "]" }
atom         = INT | FLOAT | TEXT | "True" | "False" | "result" | ID
             | call | "(", expr, ")" | "[", [ list(expr) ], "]"
call         = path, "(", [ list(expr) ], ")"
```

A dotted call is a statically resolved module function, intrinsic or constructor. The parser consumes a path as a call when followed by an opening parenthesis. Otherwise dots project fields or resolve qualified constants. Indexing in an expression never specializes a function. Type arguments on calls are inferred. `result` is valid only inside `ensures`.

Postfix binds most tightly, then unary, multiplication, addition, comparison, `and`, then `or`. Repeated binary operators at one priority associate left. Unary prefixes associate right. Comparisons cannot be chained. Write `not (a < b)` for negated comparison. Evaluate operands, arguments and aggregate elements exactly once from left to right. Only `and` and `or` short-circuit. Assignment resolves the destination, including indices, before evaluating the right side. That destination must stay valid through the store.

## 05 Modules

> **Rust preview.** The [module loader](developer/data-and-modules.md) supports local source imports, aliases, visibility and `--source-dir`. The compiler provides `std.text`, `std.io`, `std.fs`, `std.vec`, `std.string` and `std.map`. Constants and library builds are future work.

One file defines one module. The build command takes a root file and an optional source directory. By default the source directory is the root file's parent. `import math.vector as vec` resolves to `math/vector.spy` below that directory. Paths are case-sensitive. Reject ambiguous names, filesystem aliases for the same module, paths escaping the source root and cyclic imports. A compiler must diagnose a cycle with the import chain. There is no executable module initialization.

- Imports precede definitions. `import a.b` binds `b`. `from a.b import f as g` introduces only `g`. No wildcard imports or automatic re-exports.
- The `std` prefix resolves to the selected toolchain's versioned standard library. Core primitive types, constructors and intrinsics are predeclared. Other library names require imports. Building from a source file must not fetch dependencies or run build scripts.
- Names are private unless `pub` appears on the declaration. Fields and variants of public types are public in Edition 1. A public signature cannot expose a private type. A public constant is part of its module interface.
- Collect declaration headers before checking bodies. Forward calls are legal. Module, type, function, parameter and local bindings cannot silently shadow visible names. Separate function scopes may reuse local names. Branch-local names do not escape their suite.
- A native executable has exactly one root `def main() -> i32`, optionally declaring effects. It has no generic parameters, preconditions or borrowed result. Imported modules cannot supply the entry. A library build has no entry. Device kernels have their own entry convention.
- Constants have explicit types and use literals, earlier acyclic constants, primitive operations and fixed-size constructors. No IO, dynamic allocation, foreign calls or unbounded computation occurs during evaluation. Evaluate for the **target** data layout. Invalid constant arithmetic is an error even in an unused declaration.

## 06 Types

### Primitive and composite types

| Spelling | Meaning and permitted values |
|---|---|
| `bool` | Exactly `True` or `False`. Cannot participate in integer arithmetic |
| `i8 i16 i32 i64` | Signed two's-complement integers of the specified widths |
| `u8 u16 u32 u64` | Unsigned integers of the specified widths |
| `usize isize` | Unsigned and signed pointer-width integers. Both initial Linux targets are 64-bit |
| `f32 f64` | Binary32 and binary64 floating-point values |
| `unit` | One value, written `unit()`. A bare return produces it |
| `str` | Borrowed, read-only UTF-8 byte sequence. String literals have static storage |
| `Array[T, N]` | N contiguous inline elements, with N a nonnegative integer literal |
| `ref[T]`, `mutref[T]` | Non-null shared or exclusive reference to a single T |
| `view[T]`, `edit[T]` | Read-only or exclusive contiguous slice with an element count |
| `Buffer[T]` | Unique owner of a dynamically sized initialized sequence |
| `Option[T]` | Exactly `some(T)` or `none()`. No implicit null |
| `Result[T, E]` | Exactly `ok(T)` or `err(E)`. Must be handled, propagated or returned |
| Named structs and enums | Nominal records and closed discriminated unions |
| `Ptr[T]` | Raw address in System profile only. No implicit reference conversion |

An expression has one static type after inference. Named types from different declarations remain distinct even with identical representation. Instantiations are invariant in type parameters. There is no dynamic `Any`, inheritance, implicit boxing, runtime method discovery or implicit signedness conversion.

### Inference rules

1. Parameters, results, named fields, constants and foreign signatures require annotations. A local annotation constrains the initializer. `x: T = e` is the immutable shorthand for `let x: T = e`. Only `var` permits replacement.
2. Use a known expected type for an unsuffixed literal. Otherwise use the concrete sibling operand if available, then default integers to `i32` and decimals to `f64`. A negative integer literal is range-checked with its sign, so `-2147483648` fits `i32`. An unrepresentable literal fails without widening.
3. Binary numeric operands must agree exactly. An integer literal may specialize to an integer type and a decimal literal to a float type. Combining previously bound `i32` and `i64` values requires an explicit conversion. Comparisons produce `bool`. Conditions accept only `bool`.
4. Calls unify each argument with a formal parameter and the expected type with the return type. Solve all generic positions before defaulting remaining numeric literals. Reject conflicting or unresolved parameters. `let x = none()` needs context. `let x: Option[i32] = none()` is complete.
5. Nonempty array literals have one element type and an exact element count. Empty arrays require an expected `Array[T, 0]`. There is no automatic array-to-slice coercion.
6. A mutable binding can hold multiple values over time but cannot change type. Reading before initialization is invalid. Every declaration initializes its binding. Loading a moved value is invalid even if the original bits remain in memory.

### Records, variants and generics

> **Rust preview.** The [implemented subset](user/data-and-modules.md) supports nested values up to four cells, local buffer fields, optional enum payloads and up to two generic parameters over `i32` and `bool`. Single bare type parameters additionally specialize for the [new scalars and strings](user/standard-library.md). The full bounds below describe Edition 1.

```spy
pub struct Point:
    x: i32
    y: i32

pub enum Reading:
    Missing
    Found(i32)

pub def select[T: Copy](flag: bool, a: T, b: T) -> T effects():
    if flag:
        return a
    else:
        return b

def unpack(r: Reading) -> i32:
    match r:
        case Reading.Missing:
            return 0
        case Reading.Found(value):
            return value
```

Construct a record positionally in declaration order, for example `Point(3, 4)`. Construct variants with `Reading.Found(7)` or `Reading.Missing()`. In a pattern a nullary variant omits parentheses. Matching is exhaustive and has no fallthrough. A wildcard must be last. Duplicate arms are errors. The compiler must refuse a wildcard or ignored payload that would lose a linear resource.

User-defined generics in Edition 1 have a closed set of compiler-known bounds. A body is checked for all types satisfying its declared bounds. `Copy` permits plain duplication, `Send` permits transferring ownership across tasks, `Sync` permits cross-task shared access and `Plain` permits typed device transfer of supported fixed-layout data. There are no user assertions of these properties in safe code. `Plain` implies `Copy` and excludes references, padding with unspecified contents and invalid bit patterns such as arbitrary bytes interpreted as booleans.

An unconstrained T must be handled as potentially linear. Size recursion through direct fields is rejected. Compile finite, concrete generic instances on demand. Reject a specialization chain that expands without bound. No general operator overloading or compile-time plugin execution is required.

## 07 Values and layout

### Arithmetic and comparisons

| Operation | Rule for ordinary operators | Alternative with explicit behavior |
|---|---|---|
| Integer `+`, `-`, `*`, unary minus | Exact mathematical answer must fit the destination at each operation | `checked_add`, `checked_sub`, `checked_mul` return a Result. Named wrapping and saturating operations are explicit |
| Integer `/`, `%` | Divisor must be nonzero. Signed minimum divided by −1 is forbidden for both. Quotient truncates toward zero. Remainder has the dividend's sign or is zero | `checked_div` and `checked_rem` return a typed arithmetic error |
| Integer conversion | No implicit widening, narrowing or sign change | `to_i32(x)` and analogous fallible conversions return a Result. Explicit lossless widening functions return the destination directly |
| Floating point | Round to nearest, ties to even. Preserve signed zero and IEEE special values. Division follows floating-point semantics. Float remainder is outside Core | Explicit `fma` requests fused rounding. No implicit reassociation or fast-math in either build mode |
| Equality | Same-type scalars and bool. For floats NaN compares unequal even to itself | Named library functions for aggregates, text and approximate comparison |
| Ordering | Same-type numeric values. Ordered comparisons with NaN yield False | No implicit pointer ordering |
| Logical operations | `not`, `and`, `or` take booleans only | `and` evaluates the right side only after True, `or` only after False |

An expression such as `(x + 1) - 1` must establish safety for the intermediate addition. Rewriting away a potentially invalid operation before checking would change the language. Named wrapping arithmetic uses the value modulo 2 to the power of the operand width and reinterprets signed results in two's complement. Saturating arithmetic clamps to the representable endpoints.

### Arrays, slices and strings

> **Implementation note.** The following rules target Edition 1. The current Rust subset uses nonnegative `i32` indices, `i32` lengths and local `i32` or `bool` elements. Slices require proven bounds. Preview syntax also allows `a[lo:hi]`, `view(a, lo, hi)` and `edit(a, lo, hi)`. Loans last through their last possible use, including deferred uses. See [preview semantics](user/arrays-and-loops.md).

- `len(s)` returns a `usize`. Array lengths are known constants. Length means elements for arrays and views, bytes for strings. Indices must be `usize`. Negative, one-past-end and unchecked dynamic indices are invalid. An ordinary `a[i]` requires proof of `i < len(a)`.
- When the condition is unknown use `get(view(a), i)` returning `Option[T]` for Copy elements. `slice(v, start, end)` returns `Result[view[T], Bounds]`. Valid ranges satisfy `start <= end <= len(v)`. An empty slice at the end is valid. Reversed bounds produce an error.
- `for i in 0..len(s)` binds a `usize` index and provides the upper-bound fact while length and storage identity remain valid. Replacing or resizing the backing object invalidates facts about its old length.
- String literals have static UTF-8 storage. `bytes(text)` exposes a read-only byte view. Direct text indexing is unavailable. `utf8(v)` validates a byte view and returns `Result[str, InvalidUtf8]` tied to the input root. Neither operation allocates. Text slicing must validate character boundaries.

### Representation on the first two targets

The initial targets are little-endian Linux x86-64 and AArch64. Integer and float sizes in bytes are their widths divided by eight. Their alignments equal their byte sizes. A stored boolean occupies one byte with only 0 and 1 valid. `unit` has size zero and alignment one. A single reference takes one pointer. A view or string contains a pointer followed by a `usize` length. Empty views permit a properly aligned non-dereferenceable sentinel. No nonempty view may exceed its live allocation.

Inline arrays use the element size as the stride. A zero-length array retains element alignment. Records lay fields in declaration order, rounding each offset up to its alignment and the final size up to the maximum alignment. Enums use a zero-based `u32` tag in declaration order, alignment padding, then storage for the largest payload. Overall alignment is the maximum of tag and payload alignments. Only the active payload may be read. Reject size and alignment arithmetic that cannot be represented on the target.

For example, a record with `u8`, `u32` and `u16` fields has offsets 0, 4 and 8 and total size 12. Padding must never be exposed as initialized bytes by safe code. Runtime handles, internal calling conventions and generic symbol names remain compiler-private. These rules do not authorize passing a language aggregate blindly to C.

## 08 Memory

> **Rust preview.** [Working ownership rules](user/ownership.md) cover local scalar references, array and buffer loans, single-origin shared view returns, moves and release of `Buffer[i32]`, direct `try` bindings and `match` on `buffer_zeroed`, plus block cleanup. `system_allocator(limit)` sets an optional per-request element limit. The preview uses `i32` lengths. The [region preview](user/regions-and-effects.md) adds local generations over moved buffers or edited arrays and `effects` clauses. The [extended ownership preview](user/data-and-modules.md) supports explicit `borrows` and local structs with buffer fields. Reinitialization and whole owning records across calls remain design targets.

### Ownership classes

| Class | Examples | Copy and exit rule |
|---|---|---|
| Copy values | Integers, floats, booleans, shared references and shared views | Duplicating a view preserves its original storage dependency |
| Exclusive loans | `mutref[T]`, `edit[T]` | Cannot be copied. May be reborrowed for a shorter period or allowed to expire |
| Linear owners | `Buffer[T]`, arena handles, file handles, task tickets | Must be returned, moved into another owner, consumed explicitly or covered by valid deferred cleanup on every exit |
| Composites | Structs, arrays, options and results | Copy only if every payload is Copy. Containing a linear payload carries its handling obligation |

A Copy value may be ignored unless the type has a must-handle rule such as Result. Passing a named non-Copy value by value requires `move name`. The same rule applies to returning it, rebinding it or consuming it in a match. A fresh function result can initialize its destination directly. Moving from an individual field, an indexed element or through a borrowed reference is disallowed in Edition 1. Move the whole owner or use an explicit library operation that leaves a valid replacement.

```mermaid
stateDiagram-v2
    [*] --> Owned: initialize
    Owned --> Reading: shared loan
    Reading --> Owned: last shared use
    Owned --> Writing: exclusive loan
    Writing --> Owned: last exclusive use
    Owned --> Moved: transfer to another binding
    Owned --> Released: explicit release
    Moved --> Owned: reinitialize mutable binding
    Moved --> [*]
    Released --> [*]
```

The diagram describes one binding. A move establishes the destination's ownership. A released mutable slot can also be initialized afresh. Neither operation makes old views valid again.

### Borrow formation and access

| Form | Requires | Result |
|---|---|---|
| `ref(x)` | A live readable place | Shared reference to that place |
| `mutref(x)` | A live mutable place with exclusive access | Exclusive reference to that place |
| `view(a)` | An array, buffer or compatible slice | Shared access to the current elements |
| `edit(a)` | Mutable array, buffer or eligible exclusive slice | Exclusive access to those elements |
| `read(r)` | Valid single reference to Copy data | Copies the referenced value |
| `write(r, value)` | Exclusive single reference to Copy data | Writes through the reference and returns unit |

A shared loan permits reads and excludes overlapping writes, movement, release or invalidation. An exclusive loan excludes all conflicting access, including reads through the original owner. The loan holder can create a shorter reborrow. Suspend conflicting parent permissions until the child ends. A by-value loan argument obeys the move rule. Intrinsics such as `read`, `write` and `len` inspect or access through a handle without taking its ownership.

An immutable owner may be released or moved. Mutating its elements through `edit` requires a mutable owner. A parameter of type `edit[T]` allows mutation of its elements without rebinding the parameter. An owner cannot be silently replaced if that would discard its previous resource.

### How lifetimes are inferred

A **root** is the storage identity a reference depends on. A projection records the field or element range it reaches. A loan is live from creation through its last possible use, including a scheduled cleanup, an outstanding task or a pending device event. A stored reference carries its dependencies with every copy.

1. Assign roots to parameters, locals, statics, explicit allocations and region generations. Propagate possible roots through bindings, field access, calls and branches.
2. At a join, retain a union of possible origins and the intersection of definitely initialized places. A move on only one branch prevents subsequent use unless the moved path is reinitialized. Every linear obligation must be satisfied on each outgoing edge.
3. Distinct fields of a record may be borrowed independently if no whole-record access conflicts. Dynamic indices conservatively overlap unless proven disjoint. Use a checked split operation for two nonoverlapping writable ranges.
4. A returned view may depend on static storage or a borrowed input. A sole eligible borrowed input gives an inferred origin. With multiple candidates require an explicit `borrows(a, b)` clause listing the permitted roots. All listed inputs must remain valid while the caller uses the result. A function cannot return a loan into a local array or an owner it consumes.
5. A returned owner may transfer its own allocation to the caller. Any allocator or region it depends on must outlive it. Self-referential records, arbitrary cyclic ownership and storing a short loan in a longer-lived container are forbidden in safe Core.

```spy
def choose(flag: bool, left: view[i32], right: view[i32]) -> view[i32] borrows(left, right):
    if flag:
        return left
    else:
        return right
```

**Rejected escape.** Returning the following slice would expose a dead stack slot.

```spy
def invalid() -> view[i32]:
    let local = [10, 20]
    return view(local)
```

**Rejected overlap.** The final use of `old` keeps the shared loan live across the write.

```spy
def conflict() -> i32:
    var a = [3, 5]
    let old = view(a)
    a[0] = 7
    return old[0]
```

Reading `old[0]` into a separate integer before the store and returning that integer is valid when there are no further uses of `old`.

### Storage and explicit allocation

| Storage | Allocation and invalidation rule |
|---|---|
| Inline or stack | Fixed-size values. No implicit promotion to heap to rescue an escaping view |
| Owned buffer | Explicit allocator argument. A successful creation returns a unique owner. Failure transfers no partially initialized owner |
| Arena | Explicit backing allocator or caller-provided space. Reset advances its generation and requires all dependent owners and views to be finished |
| Optional stable append storage | Reserve a bounded address range explicitly. No relocation of live elements. Version 1 retains ordinary loan rules until a distinct disjoint-append API is specified |
| Device | Separate address space with outstanding operations tracked until completion |

`buffer_zeroed(a, n)` is permitted only for element types with a valid all-zero representation. The allocator checks count times stride, alignment and capacity before returning success. Allocation failure and size overflow are recoverable errors. An empty buffer requires no backing bytes and still carries one ownership obligation. `release(move b)` consumes the owner exactly once, using its recorded allocation provenance.

> **Rust preview.** [Collection owners](user/collections.md) provide `Vec[T]`, `HashMap[K, V]` and `String`. [Generic collection rules](user/generic-collections.md) specify the finite cell domain, allocator selection and restrictions on transferring region-backed values. Their bounded updates are `push`, `put` and `append`. Only `new` and `reserve` can allocate. Iteration binds copied values while the source stays shared.

Growable containers must expose potentially allocating growth separately from bounded operations such as `push_within_capacity`. Reallocation requires exclusive control and invalidates earlier storage facts. No ordinary collection literal, view, formatting operation, closure conversion or failed borrow check may secretly acquire heap storage. The compiler may eliminate an explicit allocation only when allocation failure, observable allocator behavior, identity and cleanup semantics are preserved.

A no-allocation function may still use registers and stack space. Stack overflow, hardware faults and external termination do not provide a cleanup guarantee. A freestanding target must document stack limits and its failure policy.

## 09 Control and effects

### Execution and exits

Functions call synchronously by default. Arguments evaluate in source order and return a single value. Core permits direct and mutual recursion through fixed signatures. Recursion is subject to the target stack limit. P0 rejects call cycles. A non-unit function must either return a value on each reachable exit or follow a statically established non-returning path. A unit function may fall through.

An `if` executes the first matching suite. A `while` re-evaluates its condition before each iteration. A range loop evaluates its two same-type integer endpoints once, then visits each integer in ascending order from the first to just before the second. A start greater than or equal to the end produces zero iterations. The iteration binding is immutable. `continue` advances the innermost loop and `break` leaves it. A match evaluates its subject once. Patterns bind immutable payloads by value.

There are no implicit user callbacks for arithmetic, comparison, conversion, iteration or cleanup. No statement can implicitly throw an exception. A standalone call must produce unit. Ignoring an error by dropping its Result is invalid.

### Errors are values

> **Rust preview.** Success and presence payloads use the seven [collection cell types](user/generic-collections.md). Concrete owner factories have a separate immediate handling rule. Error payloads also support `Overflow`, `Arithmetic`, `Bounds`, `AllocError`, `IoError` and the standard `Error` union over these categories. Constructors, calls, local bindings, assignment, explicit propagation and exhaustive two-arm matches are implemented. See [working examples](user/typed-errors.md). User enums support a single optional scalar payload per variant. Additional standard categories and nested payloads remain Edition 1 targets.

`try expr` requires `expr` to have type `Result[T, E]` and the surrounding function to return a compatible Result. Success yields T. Failure returns the error immediately after the relevant cleanups. It cannot be used with Option or implicitly inserted by the compiler.

```spy
def bump(x: i32) -> Result[i32, Overflow]:
    return ok(try checked_add(x, 1))

def bump_or_zero(x: i32) -> i32:
    match bump(x):
        case ok(value):
            return value
        case err(_):
            return 0
```

The second function explicitly chooses a fallback. The first reports overflow. The caller can tell which contract applies from the signature. The standard `Error` union accepts the categories `Overflow`, `Arithmetic`, `Bounds`, `InvalidUtf8`, `AllocError`, `IoError`, `TaskError` and `DeviceError`. An error may propagate to its identical type or from one of those categories to `Error`. A custom error must be matched and converted explicitly. Implementations must preserve its category when injecting it into `Error`.

### Cleanup

`defer` registers a direct call to a non-failing, non-suspending unit function for the current lexical suite. Its arguments must be existing local places or `move` of a local owner. Resolve binding identities at registration and read the final values on exit. Scheduled owners cannot be reassigned, moved away or released early. Ordinary intervening borrows must end before the scheduled action. Evaluate an outgoing return expression first, then run pending calls in reverse registration order, from inner scopes outward.

| Exit | Cleanup performed |
|---|---|
| Normal suite completion | All registrations in that suite |
| Return or failed `try` | Every exited suite up to the function boundary |
| Break or continue | Suites left by that edge, including the current iteration |
| Failed allocation before `defer` | Previously registered actions only |
| Process kill, stack exhaustion or machine fault | No promise of language-level cleanup |

If a cleanup operation can fail, expose a separate explicit operation returning Result. The programmer must handle it directly. Cleanup itself cannot start a task, cancel control flow or conceal a blocking operation. The compiler must check all exit edges, including those introduced by `try`.

### Effect summaries and capabilities

> **Rust preview.** Public definitions require a declared set. Private definitions can infer effects over acyclic calls and cleanup. Native operations introduce `alloc`, `free`, `io` and `block`. Other names propagate as declared bounds. See the [implementation](developer/regions-and-effects.md).

| Effect | Meaning | Required visible resource or operation |
|---|---|---|
| `alloc` | Acquire or grow dynamic storage | Allocator, arena or pool argument |
| `free` | Release storage or reset a region | Owning value or region capability |
| `io` | Interact with files, network or external devices | Explicit library operation and relevant handle |
| `block` | Potentially wait on an OS thread | Direct blocking operation or declared callee |
| `spawn` | Start concurrent work | Task scope and supplied execution budget |
| `suspend` | Yield execution until progress | Explicit join or wait operation |
| `foreign` | Cross a native ABI boundary | Declared foreign call or wrapper |
| `device` | Enqueue or synchronize GPU work | Device context, buffers and stream |

Effects are unordered sets. `effects()` is an empty upper bound. An omitted effect list on a private function is inferred over the call graph including cleanup. A public or external function must spell out its complete upper bound. A declaration may conservatively allow more than its body uses. Calls are checked against the published bound. A private cycle uses the least fixed point of the union of its direct and transitive effects.

The compiler rejects an allocation inside an empty-effect function even when hidden behind generic specialization or a private helper. A task, GPU or foreign call may require several effects simultaneously. Effects describe **what can happen**. A capability identifies **which resource can be used**. Mutation through an explicit exclusive argument is visible in its type. An empty effect set alone does not establish mathematical purity.

## 10 Verification

### Mandatory checks

Every enabled backend must consume checked code. Optimizer settings cannot weaken initialization, lifetime, move, bounds, arithmetic, effect or contract checks. A source contract has no runtime side effects. A verified precondition is a caller obligation and a body assumption. A verified postcondition is a body obligation on every normal return and a fact available to callers.

The mandatory contract fragment uses single comparisons between an integer parameter and a representable literal in `requires`, or the special name `result` and a literal in `ensures`. The operators are `<`, `<=`, `>`, `>=` and `==`. Multiple lines mean conjunction. P0 supports the i32 fragment. Only integer returns accept these postconditions in Core. Arbitrary expressions parse but must be diagnosed as outside the fragment unless separately supported by the Proof profile. A required contract must never be silently ignored.

1. Start each parameter at its declared domain. Intersect with each requirement. Reject contradictory requirements or contradictory output ranges.
2. Use exact mathematical integers inside the checker. For intervals [a,b] and [c,d], addition yields [a+c,b+d], subtraction yields [a−d,b−c] and multiplication uses the minimum and maximum of ac, ad, bc and bd.
3. Refine each branch using the condition and its complement. Model disjunctions conservatively. At merges take the smallest enclosing interval. Keep an explicit unreachable state distinct from a value with an unknown range.
4. For loops propagate facts to a fixed point. Widen toward type endpoints if growth persists. Retain structural range-loop facts only while the indexed container remains valid. Missing facts require an explicit checked operation.
5. At each call prove the argument domain is contained in the declared input range. At returns prove the inferred range lies within every promise. For recursive calls use contracts for partial correctness only. No termination claim follows from a successful range check.
6. Lower only operations with established obligations or explicit fallible behavior. Avoid introducing C signed overflow or invalid optimizer assumptions in an intermediate representation.

### Worked failure and repair

The [overflow fixture](../examples/overflow.spy) must fail for its unbounded parameter, even though its only call passes 41. At the upper endpoint, 2,147,483,647 plus one is unrepresentable. The compiler must reject the definition independently of its current callers.

| Repair | What changes |
|---|---|
| Add `requires(x <= 2147483646)` | Every call must establish a narrower input range |
| Return `checked_add(x, 1)` as a Result | Every caller must handle or propagate overflow |
| Use `wrapping_add(x, 1)` | Every input is accepted with explicitly modular semantics |

A checker that treats repeated variables as independent may fail to prove `x - x`. Report “cannot establish bound” unless an actual counterexample has been constructed. Include the relevant span, inferred domain and required range.

### A passing contract can still describe the wrong program

Consider replacing `return x * 2` in `double` with `return 0`. The preconditions still restrict `x` to [0,100] and zero is within the promised output range [0,200]. The P0 contract checker should accept the changed function. For input 21 the intended answer is 42, yet the changed function returns zero.

A useful report says **“output lies in [0,200]”**. It must not say **“doubling is correct”**. Keep a distinguishing test such as `double(21) == 42`. For this finite domain, testing all 101 allowed inputs is also practical. A future relational proof can establish `result == 2 * x` for the entire domain. The equality is outside the P0 contract grammar.

### Optional proof profile

A separate proof target may establish relational postconditions, invariants, termination arguments or refinement of an algorithm against a model. The first extension should encode finite integer obligations for a solver such as Z3. A later verifier may export terms to a checker such as Lean. An answer from a solver and a replayed proof must have different evidence labels.

- Record the exact formula, parameter domains, source and checked-IR identities, target layout, logic version, dependencies and evidence kind.
- Check that assumptions are satisfiable. An inconsistent specification cannot certify arbitrary code. Distinguish successful proof, concrete counterexample, unknown, timeout and tool failure.
- Optional proof requests do not block ordinary builds unless explicitly required by the build profile. If safety depends on an external lemma, checking that evidence becomes mandatory. An unavailable checker must fail that build.
- A backend optimization may use a proved fact only for the exact program and assumptions it describes. When a proof is absent, retain an equivalent checked operation or decline the optimization. Never remove required source validation.
- Label the claim precisely. A theorem about a function in checked IR does not verify the parser, machine-code backend, runtime, foreign libraries or physical GPU. A verified backend would require an additional refinement theorem and target semantics.

## 11 Concurrency

The Tasks profile uses **structured concurrency**. The first scheduler is a library selected by the application. A caller supplies worker capacity, task frames and queue storage. The compiler cannot turn an ordinary call into a task. A scalar program that never imports Tasks must not link a scheduler by default.

### Task protocol

1. The caller creates a scope with a bounded executor and frame pool. Creation exposes any allocation or OS effects. A spawn with insufficient space returns `TaskError` and leaves ownership of its inputs with the caller. Use a reserve-then-start API for linear inputs so a failed reservation never consumes them.
2. Starting a reserved task transfers Send owners and may lend Sync shared views or disjoint exclusive views. A mutable loan excludes host access to its range until completion is observed. A task must not store a borrowed capture beyond the scope.
3. A task ticket is linear. Join it explicitly on every outgoing path. Reject scope exit with an unresolved ticket. No detached tasks and no implicit blocking destructor. A successful join establishes completion before subsequent parent reads of the published results.
4. Cancellation requests are cooperative. A request does not release loans. The task acknowledges cancellation, runs ordinary cleanups and publishes a terminal status. The caller still joins. If a task cannot reach a cancellation point, progress is not guaranteed.
5. A bounded channel transfers ownership in FIFO order per sender. A failed send returns the unsent value. A closed and drained receive reports completion. Waiting and nonwaiting operations are different named functions with distinct effects.

### Shared memory model

Ordinary conflicting accesses from different tasks require synchronization or disjoint storage. A conflict is two overlapping accesses with at least one write. Program order, task start, successful join, matched channel transfer and mutex release followed by acquisition of the same lock generate the happens-before relation through transitive closure. Core offers no unsynchronized shared mutation.

The first atomic API supports sequentially consistent operations only. All such operations participate in a single total order consistent with happens-before. Mixing atomic and ordinary writes to overlapping storage is prohibited. A mutex gives one exclusive guard. Consume it explicitly when unlocking. Reject a suspension with a non-suspendable guard live. Data-race freedom does not eliminate starvation, lock cycles, logical races or scheduling-dependent output.

## 12 Devices

The Device profile treats GPU code as a separately checked program with typed address spaces. A host compiler supporting CPU cross-compilation does not thereby support CUDA. The first device target is a one-dimensional NVIDIA kernel lowered through a typed device representation to PTX.

### Kernel surface

```spy
kernel add(a: DeviceView[f32], b: DeviceView[f32], out: DeviceEdit[f32]):
    let i: usize = global_id()
    if i < len(out) and i < len(a) and i < len(b):
        out[i] = a[i] + b[i]
```

This Device-profile example assumes one unique global index per participating invocation. It protects the final partial block. The host API must additionally require equal logical lengths for a vector-add operation. Silently computing only the shortest prefix violates that API contract.

```mermaid
flowchart LR
    A[Host owns initialized buffers] --> B[Validate shapes and ranges]
    B --> C[Submit to explicit stream]
    C --> D[Pending event holds loans]
    D --> E[Observe terminal event]
    E --> F[Host regains access]
    D --> G[Device or completion error]
    G --> H[Quiesce or quarantine resources]
```

- **Representation.** DeviceView and DeviceEdit include device identity, allocation identity, element type, offset and length. Host code cannot dereference device addresses. Distinguish global, shared and thread-local storage. No implicit upload, download or device allocation.
- **Launch.** The host supplies device, stream, grid, block size and scratch budget. Validate dimensions, offsets, multiplication overflow, shape compatibility and output aliasing. Empty workloads complete without launching. Check that index calculation fits the device index type.
- **Kernel restrictions.** Initially allow scalar arithmetic, branches, bounded loops, declared intrinsics and proven per-index writes. Exclude host IO, indirect calls, recursion, heap allocation, task spawning and exceptions. Reject cross-thread writes without a supported disjointness argument. No arbitrary barriers in the first profile.
- **Completion.** A rejected launch creates no pending loan. A submitted launch returns an event retaining its input and output loans. A successful submission does not prove execution success. Keep storage unavailable until synchronization establishes completion. On failure, do not present partially written data as a valid computed result.
- **Numerics.** Document supported float operations, NaNs, rounding, subnormal behavior and contraction per target. Reject a target that cannot meet the requested strict semantics. Reduced precision or approximate modes require separate explicit APIs.
- **Acceptance.** Compare against a CPU reference for lengths 0, 1, block-size minus one, exactly one block and block-size plus one. Reject incompatible lengths and overlapping outputs. Test release-before-completion and driver errors on real hardware before claiming support.

Tensors are a library direction. A future tensor must expose element type, shape, strides, device and ownership. Views share storage and carry roots. A reshape requiring a copy must be a separate allocating operation. Kernel fusion is legal only when dependencies, observable failures and selected floating-point semantics are preserved.

## 13 System interfaces

### Trusted boundary

Safe Core cannot dereference raw pointers, manufacture references from integers or bypass range checks. System programs may declare an explicitly unsafe function or use a lexical unsafe block for designated low-level operations. Ordinary typing, ownership and lifetime checks continue inside that block. Unsafe authorization does not make arbitrary behavior correct.

```spy
extern "C" def device_status(code: i32) -> i32 effects(foreign, io)

pub def status(code: i32) -> i32 effects(foreign, io):
    unsafe:
        return device_status(code)
```

This is an illustrative external symbol. A real library definition and matching ABI are required to link it. The wrapper author must document external assumptions and expose all effects. Foreign code that retains pointers, invokes callbacks, allocates or blocks needs those facts in its contract. Unknown effects cannot be treated as empty. External calls require a System-capable build and an explicit link dependency.

The initial C ABI supports fixed-width integers, pointer-width integers, supported float types, raw pointers and unit returns. No generic or variadic signatures, borrowed language references, implicit string conversion, unwinding across the boundary or by-value language aggregates. String conversion must define encoding, termination, embedded NUL policy, allocation and ownership. A safe wrapper around external storage must establish lifetime, initialization, alignment, extent, aliasing and release obligations.

### Minimum standard library surface

> **Rust preview.** [Current modules](user/standard-library.md) provide immutable static text, checked byte slicing and one-shot Linux I/O. [Persistent files and owned UTF-8](user/collections.md) add explicit close and checked growth. Validation of arbitrary input bytes and formatting into arbitrary views remain Edition 1 targets.

| Area | Required operations and failure contract |
|---|---|
| Core | Option, Result, checked arithmetic, explicit conversions, length and bounded lookup |
| Memory | Allocator capability, Buffer creation and release, shared and exclusive access, explicit arena reset |
| Text | Borrowed UTF-8 validation, byte views and formatting into caller-provided space with capacity errors |
| IO | Explicit handle-based open, read, write and close. Report short transfers and failures. No automatic process-wide streams in freestanding Core |
| Tasks | Bounded executor, reserve, start, join, cancellation request, channel and mutex APIs |
| Device | Context, explicit copies, launch validation, stream submission, completion and release |

Libraries may provide additional ordinary functions. A target without an OS must be able to build Core with a custom entry and no hosted IO or scheduler. A user-supplied allocator can be backed by static memory, a region, an OS service or a device. The selected implementation must honor the capability and effect contract.

## 14 Compiler

### Rust implementation boundary

Use stable Rust for the first production-oriented host compiler. Keep the Python preview available as a reference for P0. Do not embed CPython in the generated program. When the Rust compiler supports a larger language, compare only the documented common subset.

```mermaid
flowchart TD
    A[UTF-8 source files] --> B[Lexer and indentation]
    B --> C[Handwritten parser and syntax trees]
    C --> D[Module graph and name resolution]
    D --> E[Typed HIR and effect summaries]
    E --> F[MIR control flow and explicit places]
    F --> G[Moves and loan analysis]
    F --> H[Range and contract obligations]
    G --> I[Checked MIR gate]
    H --> I
    I --> J[Cleanup and concrete layout]
    J --> K[SSA and legal optimizations]
    K --> L[Fast native backend]
    K --> M[LLVM release backend]
    K --> N[Device subset to PTX]
    L --> O[Target object and linker]
    M --> O
    N --> P[Device module]
```

### Compiler components and contracts

| Rust component | Owns | Required invariant at the boundary |
|---|---|---|
| `source` | File identities, byte ranges, UTF-8 decoding, source snapshots | A diagnostic span always refers to one input revision |
| `syntax` | Tokenizer, indentation stack, recursive descent for suites and Pratt expression parser | Every token is consumed or associated with an error. Recovery cannot produce a buildable malformed tree |
| `resolve` | Module graph, namespaces, stable declaration keys | Each use resolves to one binding or a diagnostic |
| `hir` | High-level intermediate representation with resolved names | No backend-specific instructions or unresolved syntax sugar |
| `types` | Interned types, constraints, generic substitution, effect inference | Every kept expression has a concrete type after instantiation |
| `mir` | Typed control-flow graph, storage places, temporaries and region boundaries | Every block ends in exactly one terminator. Evaluation order and cleanup obligations are explicit |
| `safety` | Initialization, moves, roots, liveness, overlapping places and effects | Every accessed place is live and authorized on every incoming path |
| `verify` | Numeric domains, branch facts, obligations and evidence records | Every mandatory goal is discharged or compilation stops |
| `layout` | Target widths, field offsets, call ABI and frame constraints | Host sizes cannot accidentally determine target representation |
| `ssa` | Single-assignment values, block parameters, dataflow and simplification | Definitions dominate uses. Every edge provides matching block arguments |
| `codegen` | Direct CPU, LLVM and optional device lowerings | Only checked units enter code generation. Every target reports feature support |
| `driver` | Command options, incremental query graph, scheduling, object cache, linking | Failed checks cannot publish a successful build or run an old binary |
| `diagnostics` | Stable error identifiers, human output and JSON | Error ordering and byte ranges are deterministic for a fixed snapshot |

Use compact per-module arenas and integer IDs for syntax and intermediate nodes. Keep stable declaration keys separate from transient arena indices. Intern repeated identifiers and types. Favor immutable query results. The compiler may allocate internally. The generated program's allocation policy does not restrict the compiler's own working memory.

### An end-to-end lowering example

For the P0 `double` function from section 02, the following snippets illustrate the future representations. They are explanatory notation, not output from the Python preview.

```text
Typed HIR
    fn double(x: i32) -> i32
    requires 0 <= x and x <= 100
    ensures 0 <= result and result <= 200
    return mul_i32(x, 2)

MIR
    entry(x: i32)
        t0 = const_i32 2
        t1 = mul_i32 x, t0        obligation O1
        return t1                obligation O2

Facts
    x in [0, 100]
    t1 in [0, 200]
    O1 discharged by representability in i32
    O2 discharged by range inclusion

Possible x86-64 body under a 32-bit integer register ABI
    lea eax, [rdi + rdi]
    ret
```

The actual instruction choice is free. If a call can originate from an unchecked ABI, an adapter must validate the domain or make the obligation explicit at the trusted boundary. Optimizers cannot assume arbitrary external callers satisfy internal contracts.

### Control-flow and memory passes

1. Normalize short-circuit expressions, matches, `try`, loops and early returns to explicit blocks. Evaluate each operand once. Record pending cleanup on each edge before ownership analysis.
2. Track a place as a root plus projections. A projection may identify a field, a particular constant index or an unknown range. Compute definitely initialized sets with forward dataflow and last uses with backward liveness.
3. Compute loans and root propagation to a fixed point. A loan begins at construction. Its live region includes all reachable uses that depend on it. Retain permissions conservatively when aliases cannot be separated. Include task captures and deferred consumption.
4. Propagate integer and length facts through the graph. Invalidate facts when their supporting places change. Model an unknown effect conservatively. Check nested control flow with returned, failed, cancelled and ordinary edges.
5. Verify the recorded cleanup plan. Expand it into concrete calls after success. Give the checked representation a distinct Rust type whose construction is private to the checker. An optimization must preserve observable order, memory validity and established arithmetic semantics.
6. Specialize generics and resolve layouts. Recheck target-dependent obligations for every concrete instantiation. Reject unsupported address spaces, recursive layouts and unresolved calls before producing objects.
7. Construct SSA using block parameters for merges. Keep memory effects and alias dependencies explicit when reordering. Validate dominance, argument arity, operand types, branch targets and cleanup exits before each backend.

### Backend strategy

| Mode | First implementation | Later optimization |
|---|---|---|
| Fast CPU | x86-64 instruction selection, simple stack slots, direct assembly emission, system assembler and linker | Linear-scan register allocation and direct object emission when profiling supports the cost |
| Release CPU | Lower the same checked code to LLVM with explicit target data layout | Inlining, dead-code elimination, vectorization and optional LTO or profile-guided builds |
| Cross CPU | Start with P0's existing C11 route through Zig CC as an oracle. Select by explicit target triple | Add native AArch64 lowering and independent ABI tests |
| GPU | Separate device legality pass before PTX emission | Kernel fusion, shared-memory planning and target-specific scheduling |

Both P0 compilers use C11 through GCC or Zig CC for optimized builds. LLVM is the planned Rust compiler release path. Preserve identical source safety semantics across modes. The first direct x86 implementation should match P0's six scalar argument restriction until it implements and tests stack arguments. At public native boundaries use the platform ABI. On x86-64 Linux, maintain stack alignment for calls and preserve callee-saved registers. On AArch64, test link register handling and stack alignment separately.

## 15 Incremental builds

**Implementation status.** The [Milestone 10 Rust compiler](developer/incremental.md) implements checked-unit reuse, resolved graph inspection, parallel native objects and link receipts. It still parses the whole project and conservatively invalidates shared layouts and specialization sets. The following design also covers future queries and daemon behavior.

### Dependency model

A build is a graph of queries over an immutable source and toolchain snapshot. Each query produces a value, a fingerprint of its observable result and the set of inputs it actually read. A source edit may require re-running a query without invalidating all its clients. Stop propagation when the relevant output fingerprint is unchanged.

```mermaid
flowchart LR
    A[Changed function] --> B[Reparse affected source]
    B --> C[Signature and contracts]
    B --> D[Body and local facts]
    C -->|Changed interface| E[Recheck dependent callers]
    D --> F[Recheck edited body]
    F --> G[New object if emitted code changed]
    E --> H[Rebuild affected clients]
    G --> I[Update link if needed]
    H --> I
```

| Edit | Required invalidation | Reuse opportunity |
|---|---|---|
| Change comment only | Source locations, debug mapping or documentation as appropriate | Typed facts and machine code if relevant bytes are unchanged |
| Replace `x * 2` by `x * 1` in the example | Body checks, implementation, inline dependents and relevant link output | Clients that consumed only the unchanged external contract |
| Tighten a precondition | Recheck all callers against the new domain | Unrelated modules and objects whose generated instructions did not change |
| Weaken a postcondition | Recheck all callers that relied on the stronger promise | Unrelated obligations |
| Change a record layout | Layout queries, ABI users, serialization and affected code | Source parsing and unrelated type results |
| Change target or CPU features | Target layout, target-dependent proofs, code generation and link | Target-independent lexical and resolution data |
| Change proof assumptions | Dependent evidence and any optimization authorized by it | Independent proofs and unrelated code |
| Change backend, flags or compiler revision | Affected generated artifacts and incompatible cache entries | Only proven-compatible earlier-phase data |

**Cache keys** must cover the language edition, compiler and representation versions, precise input dependencies, reachable specialized and inlined bodies, effects, relevant layout and contract facts, evidence policy, target triple, CPU features, build mode, backend and toolchain identity. Link keys also include startup objects, imported libraries, sysroot and linker settings.

Store immutable objects under a trusted build root. Write to temporary files and publish atomically after validation. A stale or corrupt entry is a cache miss. Never reuse executable artifacts from an untrusted cache by default. Cancel or supersede work tied to an obsolete editor revision. A daemon must produce the same observable result as a clean command-line invocation, including failures. Build order must not change diagnostic ordering.

### Cross-compilation

Distinguish the machine running the compiler, the CPU target and any separately selected device architecture. Evaluate `usize`, ABI layout, alignment, CPU features and system interfaces for the target. Report missing sysroots and target libraries before linking. Never silently substitute host libraries or execute a cross-built file. Record separate statuses for emitted object, linked executable, emulated test and hardware test.

### Performance acceptance

There is no universal speed ranking. Publish reproducible comparisons by workload. Report tool versions, source revision, target, CPU, memory, thread count, flags, safety configuration, methodology and result correctness.

| Measure | Fixture and procedure |
|---|---|
| Fresh build | Empty project cache, fixed dependency state, time from process start through final link |
| No-change build | Previous successful build intact. Report daemon and fresh-process results separately |
| Leaf edit | Change one private expression in a project of at least 100 modules. Record checks, generated objects and link time |
| API edit | Change a contract used by multiple modules. Verify every invalidated caller and compare with a clean rebuild |
| Runtime | Compare identical inputs and observable results for numerical loops, parsers, allocation-heavy workloads and task handoff |
| Memory | Peak resident memory, reserved address space, allocation count, stack high-water mark and retained bytes |
| GPU | Host setup, upload, launch, kernel, synchronization and download separately plus end-to-end latency |

For quick builds use at least 30 timed runs after documented warm-ups. Report median and p95, failure counts and cache hit counts. Report cold and warm numbers independently. A fast wrong result fails before timing. Record an explicit safety difference if a competitor disables checks. Small-file ambitions such as sub-20 ms leaf edits are goals until measured on a fixed fixture.

## 16 Tooling

### Planned CLI

| Command | Contract |
|---|---|
| `spy check main.spy` | Parse, resolve and check enabled profiles without running source or linking |
| `spy build main.spy` | Produce a native development build and report its path |
| `spy build main.spy --release` | Select the optimized backend with the same safety obligations |
| `spy build main.spy --target aarch64-linux-gnu` | Cross-compile for an explicitly supported CPU target |
| `spy build main.spy --device cuda` | Build selected kernels alongside the chosen host target |
| `spy explain main.spy --function work` | Explain storage, ownership, control flow, errors and evidence for one function. Add `--json` for tools |
| `spy verify main.spy` | Request additional proofs and report evidence and assumptions |
| `spy emit main.spy --kind mir` | Export a versioned inspection representation. Other kinds include HIR, SSA and assembly |
| `spy test` | Build and run explicitly selected project tests on a compatible execution target |
| `spy fmt --check main.spy` | Report formatting differences without editing the source |

The Rust CLI supports check, build, ir, asm, c and [explain](user/cli.md), including `--function` for reports and `--deny-alloc` for entry-point policy. Other commands and extended flags in this table remain planned. To inspect today's preview use `python3 spc.py ir examples/answer.spy --json` or the commands in the [README](../README.md). A check command must not install dependencies, invoke project code or launch the application.

### Explaining a successful check

The `spy explain` command must use the same source snapshot and checked facts as the build. It must work without executing the application. Expose a summary first, then allow navigation to an operation, its source span and the originating callee. Inferred private signatures must be as accessible as written public signatures. The example below illustrates the future report for `work` in section 02.

```text
work(a: Allocator, n: usize) -> Result[i32, Error]
  Storage    buffer_zeroed uses a, requested payload 4 * n bytes
             Actual allocator footprint unknown
  Ownership  values owns on success, sum borrows read-only
             release consumes values on each exit after acquisition
  Flow       try allocation, register defer, call sum, try result, clean up
  Failure    AllocError before acquisition, Overflow allowed by sum signature
  Evidence   static    index within data length on loop body
             static    owner consumed once on each ordinary exit after acquisition
             runtime   checked_add returns an error if the sum cannot fit
             trusted   allocator honors size, initialization and release contracts
             unknown   peak physical memory and execution time
```

Use separate evidence labels for `static`, `runtime`, `replayed proof`, `trusted` and `unknown`. A runtime check establishes behavior on the executed path. A static check records the property and its assumptions. An unrequested optional proof is marked `not requested`. Unknown optional properties remain visible. An unknown mandatory property blocks the build. A failed analysis may produce a partial report only if clearly labeled incomplete.

JSON output must identify the analyzed function, revision, target, profile and evidence per property. Each entry must identify its source location or external origin. Conditional effects must include the applicable path where known. A report must distinguish an effect allowed by a signature from one observed in the body. Invalidate stale explanations when a contributing contract, effect, target or proof assumption changes, even if the object code is reused.

### Diagnostics and AI-agent contract

Use stable error codes and UTF-8 byte offsets into a named source revision. Offsets start at zero, ranges exclude the end, and display lines and columns start at one. Columns count Unicode scalar values. Provide a separate conversion for editor protocols. Sort diagnostics by canonical file path, start offset and code. Machine mode writes one JSON document to standard output. Send progress to standard error.

The following is the planned schema for the [overflow example](../examples/overflow.spy). Byte offsets are computed from the checked-in file. The current preview has a smaller JSON schema.

```json
{
  "schema": "spy.diagnostics.v1",
  "ok": false,
  "diagnostics": [
    {
      "code": "SP3101",
      "severity": "error",
      "file": "examples/overflow.spy",
      "line": 3,
      "column": 12,
      "start": 90,
      "end": 95,
      "message": "Addition may exceed i32.",
      "inferred": [-2147483647, 2147483648],
      "required": [-2147483648, 2147483647],
      "counterexample": {"x": 2147483647},
      "suggestions": ["Handle checked_add failure.", "Review the allowed input range."]
    }
  ]
}
```

| Code family | Meaning |
|---|---|
| SP1xxx | Token, indentation, syntax, import or resolution error |
| SP2xxx | Type, inference, effect, pattern or generic error |
| SP3xxx | Arithmetic, bounds, contract or proof failure |
| SP4xxx | Initialization, move, lifetime, conflicting access or resource error |
| SP5xxx | Task, device or foreign-boundary violation |
| SP6xxx | Unsupported target, backend, toolchain or linker error |

Future CLI exit status is 0 for success, 1 for source diagnostics, 2 for invalid invocation or unavailable toolchain, 3 for an inconclusive explicitly requested verification and 4 for an internal compiler failure. A check that cannot discharge a mandatory obligation is a source failure. Keep exits of compiled programs separate from compiler status.

Agents should be able to consume public signatures, effects, borrowed roots, proof obligations and changed-query counts without scraping text. A suggested edit must reference an exact file revision. An agent must not silently relax a contract, remove a check, introduce an unsafe block or switch to a weaker proof mode to make a build pass. A correction must be rechecked and tested. Untrusted source still requires external CPU and memory limits.

## 17 Conformance

### Mandatory test matrix

Each case must have an accepted or rejected fixture and expected observable behavior. Failures must be checked for the intended diagnostic, not just a nonzero status. P0 has a [working test suite](../tests/test_compiler.py). Rows for later profiles are acceptance requirements.

| ID | Profile and case | Expected result |
|---|---|---|
| P01 | P0 · compile `answer.spy` with both native paths | Both exit 42 |
| P02 | P0 · check `overflow.spy` | Error at line 3 on the addition |
| P03 | P0 · change call to `double(101)` | Input contract failure |
| P04 | P0 · reduce output promise to `result <= 199` | Definition rejected for possible output 200 |
| P05 | P0 · pass a file ending in `.sp` | Extension diagnostic before parsing |
| P06 | P0 · unchanged build, then edit only double's implementation | No new objects on the repeat. Only double rebuilt after the edit in this fixture |
| C01 | Core · mixed indentation or an unmatched dedent | Syntax error pointing at the offending line |
| C02 | Core · `let a: u8 = 256`, `True + 1`, integer condition | Three separate rejection fixtures |
| C03 | Core · minimum signed integer, minimum divided by −1, checked overflow | Accept the literal, reject ordinary division, return the specified error from checked arithmetic |
| C04 | Core · array lengths 0 and 1, last element, index equal to length | Reject invalid direct indexing. Checked lookup returns none |
| C05 | Core · return a local view, move twice, write with a live reader | Reject each with an origin and conflict span |
| C06 | Core · read into an integer, end the last loan, then write | Accept the disjoint lifetime sequence |
| C07 | Core · move only on the true path and read after the join | Reject unless both paths establish a live value |
| C08 | Core · failure before and after deferred release registration | Zero releases before successful acquisition. Exactly one release on each later exit |
| C09 | Core · call an allocating helper from `effects()` | Reject even when the helper is private or inlined |
| C10 | Core · arena reset with a live dependent view | Reject. Accept reset after all obligations and loans end |
| C11 | Core · enum match missing one variant | Non-exhaustive match error |
| C12 | Core · tighten a dependency contract and rebuild | Same diagnostics as a clean build |
| S01 | System · foreign invocation outside authorized unsafe context | Reject. Check ABI fixtures against the target compiler |
| T01 | Tasks · return, free a loaned buffer or leave a scope before join | Reject all outstanding-ticket exits |
| T02 | Tasks · bounded queue full or cancelled task | Recover the unsent owner or receive terminal status. No double release |
| D01 | Device · vector add, mismatched lengths and pending release | Correct CPU comparison on hardware. Invalid dimensions and early release rejected |
| V01 | Proof · counterexample, timeout, incompatible evidence and contradictory assumptions | Four distinct diagnostics. No successful proof label |
| X01 | Cross · change CPU target and rebuild | Correct architecture metadata, isolated cache entries and separate execution status |

### Visibility tests

These are acceptance requirements for the planned compiler and tools. They supplement the profile tests above.

| ID | Test | Required observation |
|---|---|---|
| R01 | Inspect `work` with a counting allocator. Fail the request, then allow it | Report allocator `a`, no owner on failure and one release after success. Do not present payload bytes as peak memory |
| R02 | Call the two-input `choose` example, then invalidate one possible root before the returned view's last use | Reject the conflict and identify both potential roots, the invalidation and the later use |
| R03 | Sum the initialized two-element overflow fixture from section 02 | Report the failing checked operation and cleanup edge. Observe one release and the forwarded error |
| R04 | Run the weak `double` mutation from section 10 | Range checks still pass. The independent arithmetic test fails. No report claims the full algorithm was verified |
| R05 | Add a transitive allocation beneath a function declaring `effects()` | Both incremental and clean checks reject the change. Include the call chain and discard the stale explanation |
| R06 | Change only a foreign implementation assumption or target | Re-evaluate relevant evidence and preserve the trusted label. Never promote external assumptions to static proofs |
| R07 | Inspect a task or GPU operation before and after completion | Report who holds the loan and which event returns access. A cancellation request or successful submission alone cannot release it |

### Implementation sequence

1. **Freeze P0 compatibility first.** Capture positive and negative fixtures from the existing Python tool. Implement the Rust lexer, parser, scalar rules and stable diagnostics. Do not change the language to match accidental Python parsing behavior.
2. **Implement checked control flow.** Add loops, variable state, block parameters, fallible arithmetic and result handling. Compare direct and optimizing outputs against an independent evaluator.
3. **Add storage in layers.** Start with inline arrays, records and views. Introduce ownership, loans, cleanup and failure injection before exposing dynamic allocation. Test every exit and branch join.
4. **Scale builds.** Introduce modules, stable identities, dependency invalidation, cross-target ABI fixtures and a daemon. Track correctness and timings for cold, warm and edited workloads.
5. **Add isolated profiles.** Require the relevant conformance rows before claiming System, Tasks, Device or Proof support. Preserve a small Core that has no scheduler, driver or theorem-prover startup dependency.
6. **Bootstrap only when Core is sufficient.** Implement the compiler in SPython once text processing, collections, memory, diagnostics, module loading and file IO can support it. Use the Rust compiler to build stage A, stage A to build B and B to build C. Compare reproducible B and C artifacts and run the same conformance tests on each. Matching bytes establish reproducibility under the tested toolchain, not compiler correctness.

### Change policy

The baseline fixes file naming, syntax, arithmetic semantics, explicit allocation, ownership, effects and backend-independent safety requirements. Future breaking changes require an edition decision, a migration example and regression tests. Backend substitutions and optimizations do not require a language edition when all observable rules are preserved. The first Rust milestone is **P0 compatibility**. Full Core conformance requires the later gates above.
