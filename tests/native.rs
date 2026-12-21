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
