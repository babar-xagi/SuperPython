//! End-to-end tests against the actual Rust CLI. No Python interpreter required.
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const SPY: &str = env!("CARGO_BIN_EXE_spy");
const ANSWER: &str = include_str!("../examples/answer.spy");
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "spy-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn invoke(&self, source: &str, args: &[&str], ok: bool) -> Value {
        fs::write(self.0.join("input.spy"), source).unwrap();
        let out = Command::new(SPY)
            .current_dir(&self.0)
            .args(args)
            .args(["input.spy", "--json"])
            .output()
            .unwrap();
        let report: Value =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{out:?}"));
        assert_eq!(out.status.code(), Some(if ok { 0 } else { 1 }), "{report}");
        assert_eq!(report["ok"], ok);
        report
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn contracts_and_boundaries() {
    let f = Fixture::new();
    let error = f.invoke(include_str!("../examples/overflow.spy"), &["check"], false);
    assert_eq!(error["line"], 3);
    assert_eq!(error["column"], 12);
    assert!(error["message"].as_str().unwrap().contains("2147483648"));
    f.invoke(include_str!("../examples/guard.spy"), &["check"], true);
    for (old, new) in [
        ("double(21)", "double(101)"),
        ("x >= 0", "x >= 101"),
        ("x * 2", "x * 3"),
        ("if x < 0", "if x"),
    ] {
        f.invoke(&ANSWER.replace(old, new), &["check"], false);
    }
}

#[test]
fn grammar_and_types() {
    let f = Fixture::new();
    for expr in [
        "-2147483648",
        "0x7fff_ffff",
        "(1 + 2) * 0b101",
        "1 +\n        2",
    ] {
        f.invoke(
            &format!("# comment\r\ndef main() -> i32:\r\n    return ({expr})"),
            &["ir"],
            true,
        );
    }
    for expr in [
        "True",
        "2147483648",
        "-2147483648 - 1",
        "0x_1",
        "1__0",
        "1 < 2 < 3",
        "1 + True",
        "1 / 0",
        "main()",
        "1 *",
        "1 #\n    return 2",
        "missing",
        "()",
    ] {
        f.invoke(
            &format!("def main() -> i32:\n    return {expr}"),
            &["check"],
            false,
        );
    }
    for text in [
        "",
        "import os",
        "def main() -> i32:\n  return 1",
        "def main() -> i32:\n\treturn 2",
        "def main() -> i32:\n    return f()\ndef f() -> i32:\n    return main()",
    ] {
        f.invoke(text, &["check"], false);
    }
}

#[test]
fn unsupported_target_does_not_publish() {
    let f = Fixture::new();
    f.invoke(ANSWER, &["build", "--target", "aarch64"], false);
    assert!(!f.0.join("build").exists());
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn native_execution_and_invalidation() {
    let f = Fixture::new();
    for mode in ["direct", "opt"] {
        let args = ["build", "--backend", mode];
        let run = |src: &str, expected: i32| {
            let report = f.invoke(src, &args, true);
            let status = Command::new(report["binary"].as_str().unwrap())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(expected), "{src}");
            report
        };
        assert_eq!(run(ANSWER, 42)["reused"], 0);
        assert_eq!(run(ANSWER, 42)["reused"], 4);
        let edit = run(&ANSWER.replace("x * 2", "x * 1"), 21);
        assert_eq!(edit["compiled"], serde_json::json!(["double"]));
        // An identical caller object cannot bypass a new precondition.
        f.invoke(&ANSWER.replace("x <= 100", "x <= 20"), &args, false);
        run(include_str!("../examples/choose.spy"), 7);
        run(include_str!("../examples/guard.spy"), 42);
        run("def main() -> i32:\n    return 3 + 4 * 5 - 2", 21);
        run("def main() -> i32:\n    return -1", 255);
        run(
            "def main() -> i32:\n    return pick(True, -2147483648, 1, 2, 3, 4)\ndef pick(ok: bool, a: i32, b: i32, c: i32, d: i32, e: i32) -> i32:\n    if ok:\n        if a < b:\n            return e\n        else:\n            return d\n    else:\n        return c",
            4,
        );
    }
}

const WINDOW: &str = include_str!("../examples/window.spy");
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
const SEARCH: &str = include_str!("../examples/search.spy");
const BOUNDS: &str = include_str!("../examples/bounds.spy");

fn program(lines: &str) -> String {
    format!("def main() -> i32:\n    {}", lines.replace('\n', "\n    "))
}

impl Fixture {
    fn rejects(&self, body: &str, message: &str) {
        let report = self.invoke(&program(body), &["check"], false);
        assert!(
            report["message"].as_str().unwrap().contains(message),
            "{body}\n{report}"
        );
    }
}

#[test]
fn array_shapes_types_and_loans() {
    let f = Fixture::new();
    for (body, error) in [
        ("let a = []", "annotation"),
        ("let a: Array[i32, 3] = [1, 2]", "length"),
        ("let a = [1, True]", "element type"),
        ("let a = [1, 2)", "delimiter"),
        ("var a = [1]\na[0] = False", "element type"),
        ("let a = [1]\nreturn a[True]", "i32 index"),
        ("let a = [1]\na[0] = 2", "immutable"),
        ("let a = [1]\nlet x = edit(a)", "immutable"),
        ("var a = [1]\nlet s = view(a)\ns[0] = 3", "shared"),
        (
            "var a = [1]\nlet s = a[:]\na[0] = 3\nreturn s[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet s = view(a)\nlet w = edit(a)\nreturn s[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet w = edit(a)\nlet original = a[0]\nreturn w[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet w = edit(a)\nlet v = view(a)\nreturn w[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet w = edit(a)\nlet v = edit(a)\nreturn w[0]",
            "borrowed",
        ),
        (
            "var a = [1]\nlet w = edit(a)\nlet v = view(w)\nw[0] = 2\nreturn v[0]",
            "borrowed",
        ),
        ("let a = [1]\nlet s: view[bool] = view(a)", "matching"),
        ("let a = [1]\nlet x = view(a)\nreturn x", "scalar"),
    ] {
        f.rejects(body, error);
    }
}

#[test]
fn checked_bounds_and_repeated_stores() {
    let f = Fixture::new();
    let error = f.invoke(BOUNDS, &["build"], false);
    assert_eq!(
        (error["line"].as_u64(), error["column"].as_u64()),
        (Some(6), Some(26))
    );
    assert!(error["message"].as_str().unwrap().contains("in bounds"));
    assert!(!f.0.join("build").exists());
    for (body, error) in [
        ("let a = [1]\nreturn a[-1]", "index"),
        ("var a = [1]\na[len(a)] = 2\nreturn 0", "index"),
        ("let a: Array[i32, 0] = []\nreturn a[0]", "index"),
        ("let a = [1, 2]\nlet s = a[2:1]\nreturn 0", "slice bounds"),
        (
            "var a = [1, 2]\nlet s = edit(a, 0, 3)\nreturn 0",
            "slice bounds",
        ),
        ("let a = [1, 2]\nlet s = a[-1:]\nreturn 0", "slice bounds"),
        (
            "let a = [1, 2]\nlet s = a[1:]\nlet t = s[:2]\nreturn 0",
            "slice bounds",
        ),
        (
            "var a = [1]\nvar i = 0\nwhile i <= 1:\n    a[i] = 0\n    i = i + 1\nreturn 0",
            "index",
        ),
        (
            "var a = [2147483646]\nfor i in 0..2:\n    a[0] = a[0] + 1\nreturn 0",
            "overflow",
        ),
        (
            "var x = 0\nwhile x >= 0:\n    x = x + 1\nreturn x",
            "overflow",
        ),
        (
            "var i = 0\nlet ok = i < 1\ni = 1\nlet a = [1]\nif ok:\n    return a[i]\nreturn 0",
            "index",
        ),
    ] {
        f.rejects(body, error);
    }
}

#[test]
fn checked_exits_scopes_and_mutation() {
    let f = Fixture::new();
    for (body, error) in [
        ("break", "outside loop"),
        ("continue", "outside loop"),
        ("let x = 1\nx = 2", "immutable"),
        ("var x = 0\nx = False", "assignment type"),
        ("x = 2", "existing scalar"),
        ("var x = 1\nlet x = 0", "duplicate"),
        ("if True:\n    let x = 1\nreturn x", "unknown local"),
        ("if True:\n    return 1", "every path"),
        ("while True:\n    return 0", "every path"),
        ("while 1:\n    break", "bool"),
        ("for i in False..1:\n    pass", "i32"),
        ("for i in 0..True:\n    pass", "i32"),
        ("for i in 0..2:\n    i = 1", "immutable"),
        ("for i in 0..2:\n    pass\nreturn i", "unknown local"),
        ("while True:\n    continue\n    break", "unreachable"),
        (
            "if True:\n    return 1\nelse:\n    return 2\nreturn 3",
            "unreachable",
        ),
    ] {
        f.rejects(body, error);
    }
}

#[test]
fn branch_joins_contracts_and_loop_invariants() {
    let f = Fixture::new();
    for (body, error) in [
        (
            "var i = 0\nif flag:\n    i = 1\nlet a = [1]\nreturn a[i]",
            "index",
        ),
        (
            "var i = 0\nif flag:\n    i = 1\nvar a = [0, 0]\na[i] = 2147483647\nreturn a[1] + 1",
            "overflow",
        ),
        (
            "var x = 0\nwhile flag:\n    x = 2147483647\n    break\nreturn x + 1",
            "overflow",
        ),
        (
            "ensures(result <= 2)\nvar x = 0\nfor i in 0..3:\n    x = x + 1\nreturn x",
            "return requires",
        ),
    ] {
        let code = program(body).replace("main()", "test(flag: bool)")
            + "\ndef main() -> i32:\n    return test(False)";
        let e = f.invoke(&code, &["check"], false);
        assert!(e["message"].as_str().unwrap().contains(error), "{e}");
    }
    let contract = "def small(x: i32) -> i32:\n    requires(x < 2)\n    return x\ndef main() -> i32:\n    for i in 0..3:\n        let y = small(i)\n    return 0";
    let e = f.invoke(contract, &["check"], false);
    assert_eq!(e["line"], 6);
    assert!(e["message"].as_str().unwrap().contains("small.x requires"));
    f.invoke(
        &program("var i = 0\nwhile i < 2147483647:\n    i = i + 1\nreturn i"),
        &["check"],
        true,
    );
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn native_arrays_slices_and_control_flow() {
    let f = Fixture::new();
    let dynamic = "def tail(n: i32) -> i32:
    requires(n >= 0)
    requires(n <= 3)
    let data = [10, 20, 22]
    let part = data[n:]
    var total = 0
    for i in 0..len(part):
        total = total + part[i]
    return total
def main() -> i32:
    return tail(1)";
    let guarded = "def at(i: i32) -> i32:
    let a = [1, 42]
    if i < 0:
        return 0
    if i >= len(a):
        return 0
    return a[i]
def main() -> i32:
    return at(1)";
    let cases = [
        (WINDOW.to_string(), 42),
        (SEARCH.into(), 42),
        (dynamic.into(), 42),
        (guarded.into(), 42),
        (
            program(
                "let a: Array[bool, 0] = []\nlet s = a[0:0]\nfor i in 0..len(s):\n    return 1\nreturn len(s)",
            ),
            0,
        ),
        (
            program(
                "var a = [False, True]\nlet w = edit(a)\nw[0] = w[1]\nif w[0]:\n    return 42\nreturn 0",
            ),
            42,
        ),
        (
            program(
                "var end = 3\nlet before = end\nvar x = 0\nfor i in 0..end:\n    end = 0\n    x = x + i\nreturn x + before",
            ),
            6,
        ),
        (
            program(
                "var n = 0\nwhile n < 3:\n    n = n + 1\n    if n == 2:\n        continue\n    if n == 3:\n        break\nreturn n",
            ),
            3,
        ),
        (
            program("let a = [0, 1, 42, 3]\nlet s = a[1:]\nlet t = slice(s, 1, 2)\nreturn t[0]"),
            42,
        ),
        (
            program(
                "var x = 0\nfor i in 0..3:\n    for j in 0..4:\n        if j == 1:\n            continue\n        if j == 3:\n            break\n        x = x + 1\nreturn x",
            ),
            6,
        ),
        (
            program("var x = 0\nfor i in 3..0:\n    x = 1\nwhile False:\n    x = 2\nreturn x"),
            0,
        ),
        (
            program(
                "var x = 0\nfor i in 2147483646..2147483647:\n    x = i\nreturn x - 2147483604",
            ),
            42,
        ),
        (
            program("var i = 0\nwhile i < 1000:\n    i = i + 1\nreturn i"),
            232,
        ),
    ];
    for mode in ["direct", "opt"] {
        for (source, expected) in &cases {
            let result = f.invoke(source, &["build", "--backend", mode], true);
            let status = Command::new(result["binary"].as_str().unwrap())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(*expected), "{source} {mode}");
        }
    }
}

#[test]
fn inspect_checked_ir_and_back_edges() {
    let f = Fixture::new();
    let report = f.invoke(WINDOW, &["ir"], true);
    let code = report["units"]["main"].as_array().unwrap();
    for op in [
        "array", "slice", "copy", "set", "load", "store", "jump", "jz",
    ] {
        assert!(code.iter().any(|row| row[0] == op), "missing {op}");
    }
    // The analysis precision budget must never truncate the program.
    // The first invalid access occurs well beyond 128 loop iterations.
    f.rejects(
        "let a = [1]\nfor i in 0..500:\n    if i >= 400:\n        return a[i]\nreturn 0",
        "index",
    );
    f.rejects("var i = 0\nwhile i < 500:\n    if i >= 400:\n        return 2147483647 + 1\n    i = i + 1\nreturn 0","overflow");
}

#[path = "native/tagged.rs"]
mod tagged;

#[path = "native/memory.rs"]
mod memory;

#[path = "native/regions.rs"]
mod regions;

#[path = "native/data.rs"]
mod data;

#[path = "native/standard.rs"]
mod standard;

#[path = "native/collections.rs"]
mod collections;

#[path = "native/generic_collections.rs"]
mod generic_collections;

#[path = "native/incremental.rs"]
mod incremental;
