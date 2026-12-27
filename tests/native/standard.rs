//! Regression tests exercise emitted code and read-only commands separately.
//! All filesystem operations run in the fixture's own temporary directory.
use super::*;
use serde_json::json;
const HELLO: &str = include_str!("../../examples/hello.spy");
const NUMBERS: &str = include_str!("../../examples/numbers.spy");
const NESTED: &str = include_str!("../../examples/nested.spy");
const FILES: &str = include_str!("../../examples/files.spy");
const ECHO: &str = include_str!("../../examples/echo.spy");

fn rejects(f: &Fixture, s: &str, reason: &str) {
    let v = f.invoke(s, &["build"], false);
    assert!(v["message"].as_str().unwrap().contains(reason), "{s}\n{v}");
    assert!(!f.0.join("build").exists());
}

fn main_body(body: &str) -> String {
    format!("def main() -> i32:\n    {}", body.replace('\n', "\n    "))
}

#[test]
fn invalid_text_and_snapshot_locations() {
    let f = Fixture::new();
    for bad in [
        r#""\x01""#,
        r#""\u{}""#,
        r#""\u{110000}""#,
        r#""\u{d800}""#,
        r#""\u{1234567}""#,
        r#""\u{xyz}""#,
    ] {
        rejects(
            &f,
            &main_body(&format!("return len({bad})")),
            "invalid string escape",
        );
    }
    rejects(
        &f,
        &main_body("return len(\"missing)"),
        "unterminated string",
    );
    let src = "def main() -> i32:\r\n    return len(\"é\\q\")";
    let e = f.invoke(src, &["check", "--context"], false);
    assert_eq!(e["context"]["byte_offset"], src.find('\\').unwrap());
    assert_eq!(
        e["column"],
        e["context"]["caret_column"].as_u64().unwrap() + 1
    );
    assert!(f.invoke(src, &["check"], false).get("context").is_none());
    rejects(
        &f,
        &main_body("let a = \"abc\"\nreturn a[0]"),
        "std.text.byte_at",
    );
    rejects(
        &f,
        &HELLO.replace("try text.slice", "text.slice"),
        "match or try",
    );
}

#[test]
fn explicit_io_effects_are_transitive_and_nonexecuting() {
    let f = Fixture::new();
    let report = f.invoke(
        FILES,
        &["explain", "--function", "main", "--deny-alloc"],
        true,
    );
    assert_eq!(
        report["functions"][0]["effects"]["observed"],
        json!(["block", "io"])
    );
    let detail = f.invoke(FILES, &["explain", "--function", "round_trip"], true);
    assert_eq!(
        detail["functions"][0]["effects"]["direct"],
        json!(["block", "io"])
    );
    assert!(!f.0.join("message.txt").exists());
    rejects(
        &f,
        &FILES.replace("effects(io, block)", "effects(io)"),
        "requires effect block",
    );
    rejects(
        &f,
        &FILES.replace(
            "main() -> i32 effects(io, block)",
            "main() -> i32 effects(block)",
        ),
        "requires effect io",
    );
    rejects(
        &f,
        &ECHO.replace("edit(data)", "view(data)"),
        "incorrect owner or borrow",
    );
    rejects(
        &f,
        &ECHO.replace(
            "let count = try io.read(edit(data))",
            "let pending = io.read(edit(data))\n    let count = 0",
        ),
        "unhandled Result",
    );
    rejects(
        &f,
        &ECHO.replace("std.io", "std.bad"),
        "unknown standard module",
    );
    rejects(
        &f,
        &ECHO
            .replace("let count =", "let borrow = view(data)\n    let count =")
            .replace("view(data), count", "borrow, count"),
        "borrowed",
    );
    assert!(!f.0.join("message.txt").exists());
}

#[test]
fn numeric_limits_and_conservative_proofs() {
    let f = Fixture::new();
    for (ty, lo, hi) in [
        ("i8", -128i128, 127i128),
        ("i16", -32768, 32767),
        ("i64", i64::MIN.into(), i64::MAX.into()),
        ("isize", i64::MIN.into(), i64::MAX.into()),
        ("u8", 0, 255),
        ("u16", 0, 65535),
        ("u32", 0, u32::MAX.into()),
        ("u64", 0, u64::MAX.into()),
        ("usize", 0, u64::MAX.into()),
    ] {
        let src = |value: i128| main_body(&format!("let x: {ty} = {value}\nreturn 0"));
        for v in [lo, hi] {
            f.invoke(&src(v), &["check"], true);
        }
        for v in [lo - 1, hi + 1] {
            rejects(&f, &src(v), "outside");
        }
        rejects(
            &f,
            &main_body(&format!("let x: {ty} = {hi}\nlet y = x + 1\nreturn 0")),
            "overflow",
        );
        rejects(
            &f,
            &main_body(&format!("let x: {ty} = {lo}\nlet y = x - 1\nreturn 0")),
            "overflow",
        );
    }
    rejects(
        &f,
        &main_body("let x: u64 = 18446744073709551615\nlet y = x * x\nreturn 0"),
        "overflow",
    );
    rejects(
        &f,
        &main_body("let x: i16 = 1\nlet y: u16 = 2\nlet z = x + y\nreturn 0"),
        "incompatible",
    );
    rejects(
        &f,
        &main_body("let x: f32 = 1.0e400\nreturn 0"),
        "out-of-range",
    );
    rejects(
        &f,
        &main_body("let x: f32 = 1\nreturn 0"),
        "decimal literal",
    );
    rejects(
        &f,
        &main_body("let x: f64 = 3.0\nlet y: f32 = 1.0\nlet z = x / y\nreturn 0"),
        "incompatible",
    );
}

#[test]
fn nested_layouts_reject_cycles_escapes_and_bad_projections() {
    let f = Fixture::new();
    let root = main_body("return 0");
    for (prefix, reason) in [
        (
            "struct A:\n    b: B\nstruct B:\n    a: A",
            "recursive layout",
        ),
        ("enum Cycle:\n    Again(Cycle)", "recursive layout"),
        (
            "struct A:\n    x: i32\n    y: i32\n    z: i32\nstruct B:\n    a: A\n    b: A",
            "four inline cells",
        ),
        (
            "struct A:\n    x: i32\npub struct B:\n    a: A",
            "private type",
        ),
        (
            "struct A:\n    x: Buffer[i32]\nstruct B:\n    a: A",
            "cannot be nested",
        ),
    ] {
        rejects(&f, &format!("{prefix}\n{root}"), reason);
    }
    rejects(
        &f,
        &NESTED.replace("point.y = 42", "point.z = 42"),
        "unknown field",
    );
    rejects(
        &f,
        &NESTED.replace("point.y = 42", "point.y = True"),
        "field type",
    );
    rejects(&f, &NESTED.replace("var copy", "let copy"), "immutable");
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
mod native {
    use super::*;
    use std::{io::Write, process::Stdio};
    fn run(f: &Fixture, s: &str, mode: &str, input: &[u8], expected: i32, output: &[u8]) {
        let report = f.invoke(s, &["build", "--backend", mode], true);
        let mut child = Command::new(report["binary"].as_str().unwrap())
            .current_dir(&f.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(expected), "{s}\n{mode}");
        assert_eq!(result.stdout, output, "{s}\n{mode}");
    }
    fn both(s: &str, code: i32, bytes: &[u8]) {
        let f = Fixture::new();
        for mode in ["direct", "opt"] {
            run(&f, s, mode, &[], code, bytes);
        }
    }
    #[test]
    fn standard_io_is_binary_safe_and_reports_partial_transfers() {
        both(HELLO, 42, "🐍 SPython #7\n".as_bytes());
        for mode in ["direct", "opt"] {
            let f = Fixture::new();
            for data in [&b""[..], b"A\0\xff", b"123456789"] {
                let n = data.len().min(8);
                run(&f, ECHO, mode, data, n as i32, &data[..n]);
            }
            run(
                &f,
                &ECHO.replace("view(data), count", "view(data), 9"),
                mode,
                b"",
                1,
                b"",
            );
            run(
                &f,
                &ECHO.replace(
                    "return io.write_bytes",
                    "data[0] = -1\n    return io.write_bytes",
                ),
                mode,
                b"x",
                1,
                b"",
            );
        }
        both(
            "import std.io\ndef main() -> i32:\n    match io.write_i32(-2147483648):\n        case ok(n):\n            return n\n        case err(_):\n            return 1",
            11,
            b"-2147483648",
        );
    }
    #[test]
    fn file_access_checks_paths_missing_files_and_existing_content() {
        for mode in ["direct", "opt"] {
            let f = Fixture::new();
            let path = f.0.join("message.txt");
            run(
                &f,
                &FILES.replace("message.txt", r"message.txt\0bad"),
                mode,
                b"",
                1,
                b"",
            );
            assert!(!path.exists());
            run(&f, FILES, mode, b"", 42, b"hello\n");
            assert_eq!(fs::read(&path).unwrap(), b"hello\n");
            run(&f, &FILES.replace("hello", "other"), mode, b"", 1, b"");
            assert_eq!(fs::read(&path).unwrap(), b"hello\n");
            run(
                &f,
                &FILES
                    .replace(
                        "fs.write_new(path, message)",
                        "fs.write_new(\"other.txt\", message)",
                    )
                    .replace("fs.read(path", "fs.read(\"missing.txt\""),
                mode,
                b"",
                1,
                b"",
            );
        }
    }
    #[test]
    fn utf8_slice_checks_both_boundaries_and_preserves_zero_bytes() {
        let src = r#"import std.text
import std.io
def literal() -> str:
    return "x\u{1f40d}#\0z"
def main() -> i32:
    var s = ""
    s = literal()
    match text.slice(s, 1, 7):
        case ok(part):
            match io.write(part):
                case ok(n):
                    return n
                case err(_):
                    return 2
        case err(e):
            if e == Bounds:
                return 42
            return 3"#;
        both(src, 6, "🐍#\0".as_bytes());
        for range in ["2, 7", "1, 3", "5, 4", "-1, 1", "7, 9", "2, 2"] {
            both(&src.replace("1, 7", range), 42, b"");
        }
        both(&src.replace("1, 7", "8, 8"), 0, b"");
        both(&HELLO.replace("0, 4", "0, 2"), 1, b"");
        let probe = r#"import std.text
def main() -> i32:
    let a = "é#\"\\\t\n"
    if text.equal(a, "\u{e9}#\"\\\t\n"):
        if len(a) == 7:
            match text.byte_at(a, 0):
                case some(x):
                    return x
                case none():
                    return 42
    return 1"#;
        both(probe, 195, b"");
        both(&probe.replace("a, 0", "a, 7"), 42, b"");
    }
    #[test]
    fn numeric_abi_limits_and_nan_ordering() {
        both(NUMBERS, 42, b"");
        for ty in ["f32", "f64"] {
            let src = format!(
                "def test(x: {ty}) -> bool:\n    let nan = x / x\n    if nan == nan:\n        return False\n    if nan < 0.0:\n        return False\n    if nan <= 0.0:\n        return False\n    return nan != nan\ndef main() -> i32:\n    if test(0.0):\n        return 42\n    return 1"
            );
            both(&src, 42, b"");
        }
        both(
            "def step(x: u64) -> u64:\n    if x < 18446744073709551615:\n        return x + 1\n    return x\ndef main() -> i32:\n    if step(18446744073709551614) > 9223372036854775807:\n        return 42\n    return 0",
            42,
            b"",
        );
        both(
            "def id(x: i64) -> i64:\n    return x\ndef main() -> i32:\n    var x: i64 = -9223372036854775808\n    x = x + 42\n    if id(x) < -9000000000000000000:\n        return 42\n    return 0",
            42,
            b"",
        );
    }
    #[test]
    fn nested_values_roundtrip_across_calls() {
        both(NESTED, 42, b"");
        both(
            &NESTED.replace("copy.point.y = 42", "copy.point = Pair(1, 42)"),
            42,
            b"",
        );
        both(
            &NESTED.replace("Measured(copy)", "Measured(original)"),
            2,
            b"",
        );
        both(
            "def fallback[T: Copy](x: Option[T], default: T) -> T:\n    match x:\n        case some(n):\n            return n\n        case none():\n            return default\ndef main() -> i32:\n    return fallback(some(42), 1)",
            42,
            b"",
        );
    }

    #[test]
    fn only_called_extended_instances_are_emitted() {
        let src = include_str!("../../examples/select.spy");
        both(src, 42, b"");
        let f = Fixture::new();
        let report = f.invoke(src, &["explain", "--function", "select"], true);
        let names: Vec<_> = report["functions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 5);
        for name in ["select[str]", "select[u64]", "select[f32]"] {
            assert!(names.contains(&name));
        }
        rejects(&f, &src.replace("0, limit", "-1, limit"), "outside");
        let transitive = "def id[T: Copy](a:T) -> T:\n    return a\ndef pack[T: Copy](a:T) -> T:\n    return id(a)\ndef main() -> i32:\n    return len(pack(\"Hello\"))";
        both(transitive, 5, b"");
    }
}

#[test]
fn deferred_io_rejected_and_checked_aliases_preserve_effects() {
    let f = Fixture::new();
    let code = "from std.io import write as emit
def cleanup() -> unit:
    match emit(\"done\"):
        case ok(_):
            pass
        case err(_):
            pass
def main() -> i32:
    defer cleanup()
    return 0";
    rejects(&f, code, "potentially blocking");
    let report = f.invoke(
        &code.replace("defer cleanup()", "cleanup()"),
        &["explain", "--function", "main"],
        true,
    );
    assert_eq!(
        report["functions"][0]["effects"]["required"],
        json!(["block", "io"])
    );
    rejects(
        &f,
        &HELLO.replace("io.write(part)", "io.write(1)"),
        "std.io.write",
    );
    let imported = HELLO
        .replace("import std.text", "from std.text import slice as cut")
        .replace("text.slice", "cut");
    f.invoke(&imported, &["check"], true);
}
