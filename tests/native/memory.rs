//! Exercise the CLI's ownership diagnostics and both executable backends.
use super::*;

const OWNERSHIP: &str = include_str!("../../examples/ownership.spy");
const BORROW: &str = include_str!("../../examples/borrow.spy");

fn reject(f: &Fixture, source: &str, expected: &str) {
    let report = f.invoke(source, &["check"], false);
    assert!(
        report["message"].as_str().unwrap().contains(expected),
        "{source}\n{report}"
    );
}

#[test]
fn linear_obligations_cross_control_flow_edges() {
    let f = Fixture::new();
    let moved = include_str!("../../examples/moved.spy");
    let error = f.invoke(moved, &["build"], false);
    assert_eq!(error["line"], 8);
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("use after move")
    );
    assert!(!f.0.join("build").exists());
    for (body, reason) in [
        ("return ok(0)", "unreleased Buffer"),
        ("let copy = data\n    return ok(0)", "use move"),
        ("release(data)\n    return ok(0)", "requires move"),
        (
            "release(move data)\n    release(move data)\n    return ok(0)",
            "use after move",
        ),
        (
            "defer release(move data)\n    let b = move data\n    return ok(0)",
            "reserved",
        ),
        (
            "defer release(move data)\n    release(move data)\n    return ok(0)",
            "reserved",
        ),
        (
            "defer release(move data)\n    defer release(move data)\n    return ok(0)",
            "reserved",
        ),
        (
            "if x > 0:\n        release(move data)\n    return ok(1)",
            "unreleased Buffer",
        ),
        (
            "if x > 0:\n        release(move data)\n    return ok(len(data))",
            "use after move",
        ),
        (
            "for i in 0..3:\n        let b = move data\n        release(move b)\n    return ok(1)",
            "move",
        ),
        (
            "let n = try checked_add(x, 1)\n    release(move data)\n    return ok(n)",
            "unreleased Buffer",
        ),
        (
            "let v = view(data)\n    release(move data)\n    return ok(v[0])",
            "borrowed",
        ),
        (
            "let v = edit(data)\n    let b = move data\n    defer release(move b)\n    return ok(v[0])",
            "borrowed",
        ),
    ] {
        let source = format!(
            "def test(a: Allocator, x: i32) -> Result[i32, Error]:\n    var data = try buffer_zeroed(a, 2)\n    {body}\ndef main() -> i32:\n    return 0"
        );
        reject(&f, &source, reason);
    }
}

#[test]
fn allocation_and_defer_require_explicit_inputs() {
    let f = Fixture::new();
    reject(
        &f,
        &OWNERSHIP.replace("buffer_zeroed(a,", "buffer_zeroed(0,"),
        "explicit Allocator",
    );
    reject(&f, &OWNERSHIP.replace("a, 2)", "a, False)"), "i32");
    reject(
        &f,
        &OWNERSHIP.replace("i32, Error", "i32, Overflow"),
        "AllocError",
    );
    f.rejects(
        "let a = system_allocator()\nlet b = try buffer_zeroed(a, 2)\nreturn 0",
        "requires a Result",
    );
    f.rejects("match buffer_zeroed(system_allocator(), 0):\n    case ok(_):\n        return 1\n    case err(_):\n        return 2","cannot discard");
    f.rejects(
        "let x = 0\ndefer checked_add(x, x)\nreturn x",
        "non-failing unit",
    );
    f.rejects(
        "var a = 0\nlet p = mutref(a)\ndefer write(p, 3)\nreturn 0",
        "local names",
    );
    f.rejects("let a = [1]\nrelease(move a)\nreturn 0", "Buffer owner");
}

#[test]
fn live_loans_and_escaping_storage_are_rejected() {
    let f = Fixture::new();
    for (body, reason) in [
        (
            "var x = 1\nlet p = ref(x)\nlet q = p\nx = 3\nreturn read(q)",
            "borrowed",
        ),
        ("let x = 1\nlet p = mutref(x)\nreturn 0", "mutable local"),
        (
            "var x = 1\nlet p = mutref(x)\nlet q = p\nreturn 0",
            "cannot copy",
        ),
        (
            "var x = 1\nlet p = ref(x)\nwrite(p, 2)\nreturn 0",
            "requires mutref",
        ),
        (
            "var x = 1\nlet p = mutref(x)\nlet y = x\nreturn read(p)",
            "borrowed",
        ),
        (
            "var x = 1\nlet p = mutref(x)\nwrite(p, False)\nreturn 0",
            "write type",
        ),
        (
            "var a = [1]\nlet s = view(a)\nlet t = s\na[0] = 2\nreturn t[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet s = view(a)\nif True:\n    a[0] = 2\nreturn s[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet s = view(a)\nfor i in 0..2:\n    let x = s[0]\n    a[0] = 2\nreturn 0",
            "borrowed",
        ),
        (
            "var a = [1]\nlet s = edit(a)\nlet t = edit(s)\ns[0] = 2\nreturn t[0]",
            "borrowed",
        ),
    ] {
        f.rejects(body, reason);
    }
    for (source, reason) in [
        (
            "def bad() -> view[i32]:\n    let a = [1]\n    return view(a)",
            "cannot return",
        ),
        (
            "def bad(b: Buffer[i32]) -> view[i32]:\n    return view(b)",
            "cannot return",
        ),
        (
            "def bad(x: view[i32], y: view[i32]) -> view[i32]:\n    return x",
            "one inferred",
        ),
        (
            "def take(x: edit[i32], y: view[i32]) -> unit:\n    pass\ndef bad() -> i32:\n    var a = [1]\n    take(edit(a), view(a))\n    return 0",
            "borrowed",
        ),
        (
            "def eat(x: Buffer[i32], y: i32) -> unit:\n    release(move x)\ndef bad(a: Allocator) -> Result[i32, Error]:\n    let b = try buffer_zeroed(a, 1)\n    eat(move b, try checked_add(1, 2))\n    return ok(0)",
            "unreleased Buffer",
        ),
    ] {
        reject(
            &f,
            &format!("{source}\ndef main() -> i32:\n    return 0"),
            reason,
        );
    }
    reject(
        &f,
        &BORROW.replace("return values[0]", "return len(original)"),
        "borrowed",
    );
    // A call through edit invalidates the previous array element interval.
    reject(
        &f,
        &BORROW.replace("return values[0]", "return values[0] + 1"),
        "overflow",
    );
}

#[test]
fn release_edges_are_explicit_in_the_ir() {
    let f = Fixture::new();
    let report = f.invoke(OWNERSHIP, &["ir"], true);
    let code = report["units"]["work"].as_array().unwrap();
    let mut releases = 0;
    let mut exits = Vec::new();
    for row in code {
        if row[0] == "release" {
            releases += 1;
        }
        if row[0] == "ret" {
            exits.push(releases);
            releases = 0;
        }
    }
    // Allocation failed before registration, addition failed, success.
    assert_eq!(exits, [0, 1, 1]);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn run(f: &Fixture, source: &str, expected: i32) {
    for mode in ["direct", "opt"] {
        let report = f.invoke(source, &["build", "--backend", mode], true);
        let status = Command::new(report["binary"].as_str().unwrap())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(expected), "{mode}\n{source}");
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn allocator_success_failure_empty_and_owner_transfer() {
    let f = Fixture::new();
    run(&f, OWNERSHIP, 42);
    run(
        &f,
        &OWNERSHIP.replace("system_allocator(16)", "system_allocator(1)"),
        1,
    );
    run(
        &f,
        &OWNERSHIP.replace("allocator, 40", "allocator, 2147483647"),
        2,
    );
    let source = "def forward(b: Buffer[i32]) -> Buffer[i32]:
    return move b

def consume(b: Buffer[i32]) -> i32:
    defer release(move b)
    match get(b, 3):
        case some(n):
            return n
        case none():
            return 9

def main() -> i32:
    let a = system_allocator(4)
    match buffer_zeroed(a, 4):
        case ok(data):
            var owned = forward(move data)
            if len(owned) == 4:
                owned[3] = 42
            return consume(move owned)
        case err(_):
            return 7";
    run(&f, source, 42);
    run(&f, &source.replace("owned[3] = 42", "pass"), 0);
    for (n, expected) in [(0, 9), (-1, 7), (5, 7), (2147483647, 7)] {
        run(
            &f,
            &source.replace("buffer_zeroed(a, 4)", &format!("buffer_zeroed(a, {n})")),
            expected,
        );
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn borrowed_parameters_subviews_and_last_use() {
    let f = Fixture::new();
    run(&f, BORROW, 42);
    run(
        &f,
        &program("var a = [42]\nlet s = view(a)\nlet n = s[0]\na[0] = 0\nreturn n"),
        42,
    );
    run(
        &f,
        &program(
            "var x = 2\nlet p: ref[i32] = ref(x)\nlet n = read(p)\nlet w: mutref[i32] = mutref(x)\nwrite(w, 40)\nreturn x + n",
        ),
        42,
    );
    run(
        &f,
        &program("var a = [1]\nlet e = edit(a)\nlet child = edit(e)\nchild[0] = 42\nreturn e[0]"),
        42,
    );
    let source = "def tail(a: view[i32]) -> view[i32]:
    if len(a) > 0:
        return a[1:]
    return a

def fill(a: edit[i32], value: i32) -> unit:
    for i in 0..len(a):
        a[i] = value

def main() -> i32:
    var a = [0, 1, 2, 3]
    fill(edit(a, 1, 3), 42)
    let t = tail(view(a))
    match get(t, 1):
        case some(v):
            return v
        case none():
            return 0";
    run(&f, source, 42);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn deferred_calls_use_final_values_in_reverse_order() {
    let f = Fixture::new();
    let source = "def main() -> i32:
    var x = 1
    let cell = mutref(x)
    if True:
        var first = 2
        let last = 7
        defer write(cell, first)
        defer write(cell, last)
        first = 42
    return x";
    run(&f, source, 42);
    let paths = "def set_value(a: edit[i32], n: i32) -> unit:
    if len(a) > 0:
        a[0] = n

def test(a: edit[i32], n: i32) -> Result[i32, Overflow]:
    let end = 42
    defer set_value(a, end)
    return ok(try checked_add(n, 1))

def main() -> i32:
    var a = [0]
    match test(edit(a), 2147483647):
        case ok(_):
            pass
        case err(_):
            pass
    return a[0]";
    run(&f, paths, 42);
    run(&f, &paths.replace("2147483647", "0"), 42);
    let loop_exits = "def main() -> i32:
    var x = 0
    let cell = mutref(x)
    for i in 0..5:
        let n = i + 40
        defer write(cell, n)
        if i < 2:
            continue
        break
    return x";
    run(&f, loop_exits, 42);
}
