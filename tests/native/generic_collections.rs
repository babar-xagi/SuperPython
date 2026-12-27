//! M9 tests use the same public CLI as downstream projects. Source
//! diagnostics must occur before creating build artifacts or opening files.
use super::*;

const GENERIC: &str = include_str!("../../examples/generic_collections.spy");
const REGION: &str = include_str!("../../examples/region_collections.spy");
const FILE: &str = include_str!("../../examples/transfer.spy");

fn program(extra: &str, body: &str) -> String {
    format!(
        "import std.vec\nimport std.map\nimport std.string\nimport std.fs\n{extra}\n\
        def run() -> Result[i32, Error]:\n    {}\n\n\
        def main() -> i32:\n    match run():\n        case ok(n):\n            return n\n        case err(_):\n            return 98\n",
        body.trim().replace('\n', "\n    ")
    )
}

fn rejects(src: &str, reason: &str) {
    let f = Fixture::new();
    let e = f.invoke(src, &["build"], false);
    assert!(
        e["message"].as_str().unwrap().contains(reason),
        "{src}\n{e}"
    );
    assert!(!f.0.join("build").exists());
}

#[test]
fn domains_are_invariant_and_numeric_literals_are_checked() {
    for (from, to, why) in [
        ("vec.push(data, True)", "vec.push(data, 1)", "requires"),
        (
            "map.put(scores, flag, 42)",
            "map.put(scores, 1, 42)",
            "requires",
        ),
        (
            "map.put(scores, flag, 42)",
            "map.put(scores, flag, -1)",
            "outside",
        ),
        (
            "lookup(move scores, True)",
            "lookup(move scores, 1)",
            "specialization",
        ),
        (
            "let reversed = reverse(move data)",
            "let reversed: Vec[i32] = reverse(move data)",
            "specialization",
        ),
        ("return ok(move data)", "return ok(data)", "requires move"),
        (
            "var data = try flags(heap)",
            "var data = flags(heap)",
            "try or match",
        ),
        (
            "var data = try flags(heap)",
            "var data: Vec[i32] = try flags(heap)",
            "owner type",
        ),
        ("map.new[bool, u32]", "map.new[bool, f64]", "32-bit"),
        ("vec.new(heap, 2)", "vec.new[i32](heap, 2)", "owner type"),
    ] {
        rejects(&GENERIC.replace(from, to), why);
    }
    rejects(
        &program(
            "",
            "var v = try vec.new[u8](system_allocator(), 1)\ndefer release(move v)\nlet n = try vec.push(v, 256)\nreturn ok(n)",
        ),
        "outside",
    );
}

#[test]
fn ownership_across_calls_and_early_failures() {
    let funcs = "def pass_on(v: Vec[i32]) -> Vec[i32]:\n    return move v\n\ndef discard(v: Vec[i32], n: i32) -> i32:\n    release(move v)\n    return n\n";
    for (body, why) in [
        ("let x = pass_on(v)\nreturn ok(0)", "requires move"),
        (
            "let x = pass_on(move v)\nrelease(move x)\nreturn ok(len(v))",
            "use after move",
        ),
        ("let x = pass_on(move v)\nreturn ok(0)", "unreleased"),
        (
            "defer release(move v)\nlet x = pass_on(move v)\nreturn ok(0)",
            "deferred cleanup",
        ),
        (
            "let a = vec.view(v)\nlet x = pass_on(move v)\nrelease(move x)\nreturn ok(len(a))",
            "borrowed",
        ),
        (
            "return ok(discard(move v, try checked_add(1, 2)))",
            "unreleased",
        ),
        (
            "let n = try vec.push(v, discard(move v, 1))\nreturn ok(n)",
            "use after move",
        ),
        ("return ok(discard(move v, len(v)))", "use after move"),
    ] {
        rejects(
            &program(
                funcs,
                &format!("var v = try vec.new(system_allocator(), 1)\n{body}"),
            ),
            why,
        );
    }
    rejects(
        &program(
            "def leak(v: Vec[i32]) -> i32:\n    return len(v)\n",
            "return ok(0)",
        ),
        "unreleased",
    );
    rejects(
        &program(
            "def bad(v: Vec[bool]) -> Vec[i32]:\n    return move v\n",
            "return ok(0)",
        ),
        "owner transfer requires",
    );
}

#[test]
fn file_modes_survive_return_and_parameter_boundaries() {
    rejects(
        &FILE.replace("output: Writer", "output: Reader"),
        "file mode",
    );
    rejects(
        &FILE.replace("Result[Writer, IoError]", "Result[Reader, IoError]"),
        "owner transfer requires",
    );
    rejects(
        &FILE.replace("finish(move file", "finish(file"),
        "requires move",
    );
    rejects(
        &FILE.replace("Result[Writer, IoError]", "Result[Writer, AllocError]"),
        "factory requires",
    );
    rejects(
        &FILE.replace("let closed = try fs.close(move output)", "pass"),
        "unclosed File",
    );
}

#[test]
fn arena_lifetimes_include_aliases_resets_and_deferred_owners() {
    for (change, why) in [
        ("reset(pool)", "live region owner"),
        ("let next = move data\n    reset(pool)", "live region owner"),
        ("release(move pool)", "live region owner"),
        ("let used_count = consume_vec(move data)", "cannot escape"),
    ] {
        let src = REGION
            .replace("    defer release(move pool)\n", "")
            .replace("defer release(move data)", change);
        rejects(
            &format!(
                "{src}\ndef consume_vec(v: Vec[u8]) -> i32:\n    defer release(move v)\n    return len(v)\n"
            ),
            why,
        );
    }
    rejects(
        &REGION.replace("let room = try vec.reserve", "let room = vec.reserve"),
        "unhandled Result",
    );
    rejects(
        &REGION.replace(
            "let room = try vec.reserve(data, 3)",
            "let room = try map.reserve(data, 3)",
        ),
        "expected HashMap",
    );
    let f = Fixture::new();
    let v = f.invoke(REGION, &["explain", "--function", "work"], true);
    assert!(v.to_string().contains("arena backing"));
    assert_eq!(
        v["functions"][0]["effects"]["direct"],
        serde_json::json!(["alloc", "free"])
    );
    f.invoke(REGION, &["check", "--deny-alloc"], false);
}

#[test]
fn mutation_and_iteration_guards_cover_new_methods() {
    for op in [
        "vec.clear(v)",
        "vec.reverse(v)",
        "defer vec.clear(v)",
        "let old = vec.remove(v, 0)",
    ] {
        let src = format!(
            "var v = try vec.new[bool](system_allocator(), 2)\ndefer release(move v)\nfor bit in vec.items(v):\n    {op}\nreturn ok(0)"
        );
        rejects(&program("", &src), "during iteration");
    }
    rejects(
        &program(
            "",
            "var v = try vec.new[bool](system_allocator(), 2)\ndefer release(move v)\nlet a = vec.view(v)\nvec.clear(v)\nreturn ok(len(a))",
        ),
        "borrowed",
    );
    rejects(
        &program(
            "",
            "var m = try map.new[bool,u8](system_allocator(), 2)\ndefer release(move m)\nfor value in map.values(m):\n    map.clear(m)\nreturn ok(0)",
        ),
        "during iteration",
    );
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod native {
    use super::*;
    fn both(src: &str, code: i32) {
        for mode in ["direct", "opt"] {
            let f = Fixture::new();
            let r = f.invoke(src, &["build", "--backend", mode], true);
            let out = Command::new(r["binary"].as_str().unwrap())
                .current_dir(&f.0)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(code), "{mode}\n{src}\n{out:?}");
            if src == FILE {
                assert_eq!(fs::read(f.0.join("transfer.txt")).unwrap(), b"42");
            }
        }
    }

    #[test]
    fn examples_and_factory_rollback() {
        for src in [GENERIC, REGION, FILE] {
            both(src, 42);
        }
        both(
            &GENERIC.replace("system_allocator(4)", "system_allocator(1)"),
            1,
        );
        both(
            &GENERIC
                .replace(
                    "let data: Vec[bool] = try vec.new(heap, 2)",
                    "return err(AllocError)",
                )
                .replace("    return ok(move data)\n", ""),
            1,
        );
    }

    #[test]
    fn integer_boundaries_round_trip_through_option_result_and_generic_owners() {
        let mut body = String::new();
        for (t, value) in [
            ("i8", "-128"),
            ("u8", "255"),
            ("i16", "-32768"),
            ("u16", "65535"),
            ("u32", "4294967295"),
            ("i32", "-2147483648"),
            ("bool", "True"),
        ] {
            body += &format!(
                "if True:\n    var v = try vec.new[{t}](heap, 1)\n    match vec.push(v, {value}):\n        case err(e):\n            release(move v)\n            return err(e)\n        case ok(_):\n            pass\n    let x: Option[{t}] = take(move v)\n    match x:\n        case none():\n            return ok(3)\n        case some(n):\n            if n != {value}:\n                return ok(4)\n"
            );
        }
        let functions = "def take[T](v: Vec[T]) -> Option[T] effects(free):\n    defer release(move v)\n    return vec.pop(v)\n";
        both(
            &program(
                functions,
                &format!("let heap = system_allocator()\n{body}return ok(42)"),
            ),
            42,
        );
    }

    #[test]
    fn unsigned_key_rehash_and_negative_values() {
        both(
            &program(
                "",
                r#"
var m: HashMap[u32, i16] = try map.new(system_allocator(), 2)
defer release(move m)
let a = try map.put(m, 4294967295, -32768)
let b = try map.put(m, 1, 10)
let r = try map.reserve(m, 7)
if map.contains_key(m, 4294967295):
    for key in map.keys(m):
        if key == 4294967295:
            match map.get(m, key):
                case some(x):
                    if x != -32768:
                        return ok(1)
                case none():
                    return ok(2)
    for value in map.values(m):
        if value == -32768:
            return ok(42)
return ok(3)"#,
            ),
            42,
        );
    }

    #[test]
    fn boolean_views_and_bounded_vector_operations() {
        both(
            &program(
                "",
                r#"
var v = try vec.new[bool](system_allocator(), 3)
defer release(move v)
let a = try vec.push(v, True)
let b = try vec.push(v, False)
vec.reverse(v)
let view_of_flags: view[bool] = vec.view(v)
match get(view_of_flags, 1):
    case none():
        return ok(1)
    case some(bit):
        if bit == False:
            return ok(2)
let changed: bool = try vec.set(v, 0, True)
match vec.remove(v, 1):
    case some(old):
        if old:
            if vec.contains(v, True):
                vec.clear(v)
                if len(v) == 0:
                    return ok(42)
    case none():
        pass
return ok(3)"#,
            ),
            42,
        );
    }

    #[test]
    fn region_growth_rollback_slot_reuse_and_reset() {
        both(
            &program(
                "",
                r#"
var backing = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
let pool = arena(edit(backing))
defer release(move pool)
if True:
    var m = try map.new[u8, bool](pool, 1)
    let x = move m
    var current = move x
    defer release(move current)
    let a = try map.put(current, 255, True)
    let cap = try map.reserve(current, 3)
    let same = try map.reserve(current, 1)
    match map.reserve(current, 4):
        case ok(_):
            return ok(1)
        case err(e):
            if e != AllocError:
                return ok(2)
    if arena_used(pool) != 12:
        return ok(3)
    if map.contains_key(current, 255) == False:
        return ok(4)
    map.clear(current)
    if len(current) != 0:
        return ok(5)
reset(pool)
var s = try string.new(pool, 2)
defer release(move s)
let prefix = try string.append(s, "é")
let room = try string.reserve(s, 8)
if string.equal(s, "é"):
    string.clear(s)
    if len(s) == 0:
        return ok(42)
return ok(6)"#,
            ),
            42,
        );
    }

    #[test]
    fn cross_module_transfer_and_explicit_tagged_cells() {
        let module = r#"import std.vec

pub def consume[T](items: Vec[T]) -> Option[T] effects(free):
    defer release(move items)
    return vec.pop(items)

pub def high() -> Result[u32, Bounds] effects():
    return ok(4294967295)

pub def negative() -> Option[i16] effects():
    return some(-32768)
"#;
        let source = r#"import ops
import std.vec

def main() -> i32:
    match ops.high():
        case err(_):
            return 1
        case ok(n):
            if n != 4294967295:
                return 2
    match ops.negative():
        case none():
            return 3
        case some(k):
            if k != -32768:
                return 4
    match vec.new[u32](system_allocator(), 1):
        case err(_):
            return 5
        case ok(initial):
            var items = move initial
            match vec.push(items, 4294967295):
                case err(_):
                    release(move items)
                    return 6
                case ok(_):
                    pass
            match ops.consume(move items):
                case none():
                    return 7
                case some(value):
                    if value == 4294967295:
                        return 42
                    return 8
"#;
        for mode in ["direct", "opt"] {
            let f = Fixture::new();
            fs::write(f.0.join("ops.spy"), module).unwrap();
            let r = f.invoke(source, &["build", "--backend", mode], true);
            let status = Command::new(r["binary"].as_str().unwrap())
                .current_dir(&f.0)
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(42), "{mode}");
        }
    }

    #[test]
    fn string_owner_returns_and_fallible_factory_match() {
        let functions = r#"def make(heap: Allocator) -> Result[String, AllocError]:
    let s = try string.new(heap, 4)
    return ok(move s)

def relay(input: String) -> String:
    return move input
"#;
        both(
            &program(
                functions,
                r#"
match make(system_allocator(2)):
    case ok(unexpected):
        release(move unexpected)
        return ok(1)
    case err(e):
        if e != AllocError:
            return ok(2)
let initial = try make(system_allocator())
var output = relay(move initial)
defer release(move output)
let used = try string.append(output, "é")
if string.starts_with(output, "é"):
    return ok(42)
return ok(3)"#,
            ),
            42,
        );
    }

    #[test]
    fn region_exhaustion_and_invalid_capacities_do_not_commit_cursor() {
        both(
            &program(
                "",
                r#"
var cells = [0]
let pool = arena(edit(cells))
defer release(move pool)
match map.new[bool,u32](pool, 2147483647):
    case ok(big):
        release(move big)
        return ok(1)
    case err(_):
        pass
match string.new(pool, -1):
    case ok(bad):
        release(move bad)
        return ok(2)
    case err(_):
        pass
var v = try vec.new[bool](pool, 0)
defer release(move v)
let grown = try vec.reserve(v, 1)
let n = try vec.push(v, True)
if arena_used(pool) == 1:
    if vec.contains(v, True):
        return ok(42)
return ok(3)"#,
            ),
            42,
        );
    }

    #[test]
    fn custom_policy_rejection_and_heap_backed_pool() {
        let s = REGION.replace(
            "if used == 0:",
            "if count > 2:\n        return -1\n    if used == 0:",
        );
        both(&s, 1);
        let s = REGION
            .replace(
                "var memory = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]",
                "let memory = try buffer_zeroed(system_allocator(), 16)",
            )
            .replace("edit(memory)", "move memory");
        both(&s, 42);
    }
}
