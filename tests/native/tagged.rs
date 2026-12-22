//! Drive both native code paths through the public CLI. Keep each failing
//! fixture small enough to identify the rule responsible for rejection.
use super::*;

const CHECKED: &str = include_str!("../../examples/checked.spy");
const LOOKUP: &str = include_str!("../../examples/lookup.spy");

#[test]
fn rejects_incomplete_or_ill_typed_matches() {
    let f = Fixture::new();
    for (body, reason) in [
        ("let x = none()\nreturn 0", "Option[T] context"),
        ("let x = ok(1)\nreturn 0", "Result[T, E] context"),
        (
            "let x: Result[i32, bool] = err(0)\nreturn 0",
            "payload type",
        ),
        ("let x: Option[i32] = some(True)\nreturn 0", "local type"),
        ("let x: Option[bool] = none(0)\nreturn 0", "no arguments"),
        ("let a = [some(1)]\nreturn 0", "array elements"),
        ("let x = checked_mul(1, True)\nreturn 0", "two i32"),
        ("let x = checked_div(1)\nreturn 0", "two i32"),
        ("let x = get(1, 0)\nreturn 0", "named array"),
        ("let a = [1]\nlet x = get(a, False)\nreturn 0", "i32 index"),
        (
            "var a = [1]\nlet w = edit(a)\nlet x = get(view(a), 0)\nreturn w[0]",
            "borrowed",
        ),
        ("return try some(1)", "try requires Result"),
        ("return try checked_add(1, 2)", "function returning Result"),
        (
            "match 1:\n    case some(x):\n        return x",
            "match requires",
        ),
        (
            "match some(1):\n    case some(x):\n        return x",
            "non-exhaustive",
        ),
        (
            "match checked_sub(1, 2):\n    case err(_):\n        return 0",
            "non-exhaustive",
        ),
        (
            "match some(1):\n    case some(_):\n        pass\n    case some(y):\n        pass\nreturn 0",
            "duplicate case",
        ),
        (
            "match some(1):\n    case ok(x):\n        return x",
            "expected case some",
        ),
        (
            "match some(1):\n    case some(x):\n        x = 1\n    case none():\n        pass\nreturn 0",
            "immutable",
        ),
        (
            "match some(1):\n    case some(x):\n        pass\n    case none():\n        pass\nreturn x",
            "unknown local",
        ),
        ("return 2147483647 + 1", "overflow safety"),
        ("let a = [1]\nreturn a[1]", "in bounds"),
    ] {
        f.rejects(body, reason);
    }
    let bad = CHECKED.replace("Result[i32, Error]", "Result[i32, Overflow]");
    let report = f.invoke(&bad, &["check"], false);
    assert!(
        report["message"]
            .as_str()
            .unwrap()
            .contains("cannot propagate Arithmetic")
    );
}

#[test]
fn results_must_be_handled_on_every_path() {
    let f = Fixture::new();
    let bad = include_str!("../../examples/unhandled.spy");
    let error = f.invoke(bad, &["build"], false);
    assert_eq!(error["line"], 3);
    assert!(!f.0.join("build").exists());
    for body in [
        "let r = checked_add(1, 2)\nreturn 0",
        "var r = checked_sub(1, 2)\nr = checked_add(1, 3)\nmatch r:\n    case ok(x):\n        return x\n    case err(_):\n        return 0",
        "for i in 0..2:\n    let r = checked_mul(i, 2)\n    continue\nreturn 0",
        "let r = checked_mul(1, 2)\nlet alias = r\nreturn 0",
    ] {
        f.rejects(body, "unhandled Result");
    }
    let partial = "def consume(r: Result[i32, Overflow], flag: bool) -> i32:
    if flag:
        match r:
            case ok(_):
                pass
            case err(_):
                pass
    return 0
def main() -> i32:
    return consume(checked_add(1, 2), True)";
    let report = f.invoke(partial, &["check"], false);
    assert!(
        report["message"]
            .as_str()
            .unwrap()
            .contains("unhandled Result")
    );
    // An early try exit cannot silently drop another pending Result.
    let early = CHECKED
        .replace(
            "let total =",
            "let pending = checked_add(x, 1)\n    let total =",
        )
        .replace(
            "return ok(try checked_div(total, divisor))",
            "return ok(try pending)",
        );
    let report = f.invoke(&early, &["check"], false);
    assert!(
        report["message"]
            .as_str()
            .unwrap()
            .contains("unhandled Result")
    );
}

#[test]
fn inspection_exposes_fallible_operations() {
    let f = Fixture::new();
    let report = f.invoke(CHECKED, &["ir"], true);
    let code = report["units"]["calculate"].as_array().unwrap();
    for op in ["checked_add", "checked_div", "pack", "payload", "jz_tag"] {
        assert!(code.iter().any(|row| row[0] == op), "{op}");
    }
    assert_eq!(code.iter().filter(|row| row[0] == "ret").count(), 3);
    let report = f.invoke(LOOKUP, &["ir"], true);
    assert!(
        report["units"]["lookup"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row[0] == "get")
    );
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn run_both(f: &Fixture, source: &str, expected: i32) {
    for backend in ["direct", "opt"] {
        let report = f.invoke(source, &["build", "--backend", backend], true);
        let status = Command::new(report["binary"].as_str().unwrap())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(expected), "{backend}\n{source}");
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn arithmetic_returns_errors_instead_of_trapping() {
    let f = Fixture::new();
    run_both(&f, CHECKED, 42);
    run_both(&f, &CHECKED.replace("82, 2", "2147483647, 0"), 1);
    run_both(&f, &CHECKED.replace("82, 2", "82, 0"), 2);
    for (expr, answer) in [
        ("checked_add(2147483647, 1)", 99),
        ("checked_sub(-2147483648, 1)", 99),
        ("checked_mul(65536, 65536)", 99),
        ("checked_div(3, 0)", 99),
        ("checked_rem(3, 0)", 99),
        ("checked_div(-2147483648, -1)", 99),
        ("checked_rem(-2147483648, -1)", 99),
        ("checked_add(2147483646, 1)", 255),
        ("checked_sub(12, 18)", 250),
        ("checked_mul(-6, -7)", 42),
        ("checked_div(-7, 3)", 254),
        ("checked_rem(-7, 3)", 255),
    ] {
        let source = program(&format!(
            "match {expr}:\n    case ok(x):\n        return x\n    case err(_):\n        return 99"
        ));
        run_both(&f, &source, answer);
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn lookup_checks_logical_view_bounds() {
    let f = Fixture::new();
    for (i, answer) in [
        (-2147483648, 0),
        (-1, 0),
        (0, 7),
        (1, 42),
        (2, 9),
        (3, 0),
        (2147483647, 0),
    ] {
        run_both(
            &f,
            &LOOKUP.replace("lookup(1)", &format!("lookup({i})")),
            answer,
        );
    }
    let slice = LOOKUP.replace(
        "return get(view(data), index)",
        "let s = data[1:2]\n    return get(s, index)",
    );
    run_both(&f, &slice, 0);
    run_both(&f, &slice.replace("lookup(1)", "lookup(0)"), 42);
    run_both(
        &f,
        &LOOKUP.replace("data = [7, 42, 9]", "data: Array[i32, 0] = []"),
        0,
    );
    run_both(
        &f,
        &program(
            "let a = [True, False]\nmatch get(a, 1):\n    case some(x):\n        if x:\n            return 1\n        return 42\n    case none():\n        return 2",
        ),
        42,
    );
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn payloads_survive_calls_assignment_and_loop_edges() {
    let f = Fixture::new();
    let source = "def relay(input: Result[bool, i32]) -> Result[i32, i32]:
    if try input:
        return ok(42)
    return err(3)

def choose(a: i32, b: i32, c: i32, d: i32, opt: Option[i32], r: Result[bool, i32]) -> i32:
    match relay(r):
        case err(code):
            if code == -2147483648:
                return 17
            return code
        case ok(value):
            match opt:
                case some(n):
                    return n
                case none():
                    return value

def main() -> i32:
    return choose(1, 2, 3, 4, none(), ok(True))";
    for (args, answer) in [
        ("none(), ok(True)", 42),
        ("none(), ok(False)", 3),
        ("some(-7), ok(True)", 249),
        ("none(), err(-2147483648)", 17),
    ] {
        run_both(&f, &source.replace("none(), ok(True)", args), answer);
    }
    let loops = "def main() -> i32:
    let data = [21, 42]
    var last: Option[i32] = none()
    for i in 0..3:
        match get(data, i):
            case some(x):
                last = some(x)
            case none():
                break
    match last:
        case some(answer):
            return answer
        case none():
            return 1";
    run_both(&f, loops, 42);
    let mutable = "def main() -> i32:
    var r: Result[i32, i32] = err(7)
    match r:
        case ok(_):
            return 0
        case err(code):
            r = ok(code)
    match r:
        case ok(value):
            return value
        case err(_):
            return 1";
    run_both(&f, mutable, 7);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn try_exits_the_function_from_inside_a_loop() {
    let f = Fixture::new();
    let source = "def sum(x: i32) -> Result[i32, Overflow]:
    let data = [x, 1, 1]
    var total = 0
    for i in 0..len(data):
        total = try checked_add(total, data[i])
    return ok(total)

def main() -> i32:
    match sum(40):
        case ok(n):
            return n
        case err(_):
            return 99";
    run_both(&f, source, 42);
    run_both(&f, &source.replace("sum(40)", "sum(2147483646)"), 99);
}
