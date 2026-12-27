//! Exercise the public CLI, including rejected paths that must never
//! create a binary or open a user file.
use super::*;
use serde_json::json;

const COLLECTIONS: &str = include_str!("../../examples/collections.spy");
const STRING: &str = include_str!("../../examples/string.spy");
const FILES: &str = include_str!("../../examples/handles.spy");

fn program(body: &str) -> String {
    format!(
        "import std.vec\nimport std.string\nimport std.map\nimport std.fs\n\
        def test() -> Result[i32, Error]:\n    {}\n\n\
        def main() -> i32:\n    match test():\n        case ok(n):\n            return n\n        case err(_):\n            return 99\n",
        body.trim().replace('\n', "\n    ")
    )
}

fn rejects(source: &str, reason: &str) {
    let f = Fixture::new();
    let report = f.invoke(source, &["build"], false);
    assert!(
        report["message"].as_str().unwrap().contains(reason),
        "{source}\n{report}"
    );
    assert!(!f.0.join("build").exists());
}

#[test]
fn owner_obligations_include_error_edges_moves_and_back_edges() {
    for (body, reason) in [
        ("let other = v", "requires move"),
        ("return ok(0)", "unreleased Vec"),
        (
            "let n = try vec.push(v, 2)\nrelease(move v)",
            "unreleased Vec",
        ),
        ("release(move v)\nrelease(move v)", "use after move"),
        (
            "let other = move v\nrelease(move other)\nlet n = len(v)",
            "use after move",
        ),
        (
            "defer release(move v)\nlet other = move v",
            "deferred cleanup",
        ),
        (
            "defer release(move v)\nlet n = vec.reserve(v, 4)",
            "unhandled Result",
        ),
        (
            "defer release(move v)\nlet n = map.len(v)",
            "expected HashMap",
        ),
        (
            "defer release(move v)\nlet n = try vec.push(v, True)",
            "requires",
        ),
        (
            "defer release(move v)\nfor i in 0..2:\n    let x = try string.new(system_allocator(), 0)",
            "unreleased String",
        ),
    ] {
        let end = if body.starts_with("return") {
            ""
        } else {
            "\nreturn ok(0)"
        };
        rejects(
            &program(&format!(
                "var v = try vec.new(system_allocator(), 1)\n{body}{end}"
            )),
            reason,
        );
    }
    rejects(
        &COLLECTIONS.replace("var scores", "let scores"),
        "requires var",
    );
    rejects(
        &STRING.replace("try string.new", "string.new"),
        "try or match",
    );
    rejects(&STRING.replace(": String", ": Vec[i32]"), "owner type");
    rejects(
        &program(
            "match map.new(system_allocator(), 1):\n    case ok(_):\n        return ok(1)\n    case err(_):\n        return ok(2)",
        ),
        "cannot discard",
    );
}

#[test]
fn live_views_track_storage_through_aliases_and_argument_evaluation() {
    for change in [
        "release(move v)",
        "let w = move v",
        "let n = try vec.reserve(v, 6)",
        "let n = vec.pop(v)",
        "let n = try vec.set(v, 0, 3)",
    ] {
        rejects(
            &program(&format!(
                "var v = try vec.new(system_allocator(), 1)\nlet first = vec.view(v)\nlet alias = first\n{change}\nreturn ok(len(alias))"
            )),
            "borrowed",
        );
    }
    let call = program(
        "var v = try vec.new(system_allocator(), 1)\ndefer release(move v)\nreturn ok(use(vec.view(v), try vec.reserve(v, 2)))",
    );
    rejects(
        &format!("{call}\ndef use(a: view[i32], n: i32) -> i32:\n    return len(a)\n"),
        "borrowed",
    );
}

#[test]
fn widening_must_still_reject_an_overflowing_accumulator() {
    // The counter is safe. The independent accumulator can reach MAX,
    // including on a path beyond the precise loop analysis window.
    rejects(
        &program("var n = 2147483400\nfor i in 0..400:\n    n = n + 1\nreturn ok(n)"),
        "overflow",
    );
    rejects(&program("return err(1)"), "incorrect Result payload");
}

#[test]
fn returned_loans_and_loop_carried_views_keep_the_vector_alive() {
    let source = program(
        "var v = try vec.new(system_allocator(), 1)\ndefer release(move v)\nlet a = identity(vec.view(v))\nfor i in 0..2:\n    let n = len(a)\n    let cap = try vec.reserve(v, 5)\nreturn ok(1)",
    );
    rejects(
        &format!("{source}\ndef identity(a: view[i32]) -> view[i32]:\n    return a\n"),
        "borrowed",
    );
}

#[test]
fn iterators_hold_shared_access_even_on_break() {
    for change in [
        "let n = try vec.reserve(scores, 4)",
        "release(move scores)",
        "defer release(move scores)",
        "let alias = move scores",
    ] {
        rejects(
            &COLLECTIONS.replace(
                "let size = try map.put(counts, score, score)",
                &format!("{change}\n        break"),
            ),
            "during iteration",
        );
    }
    rejects(
        &COLLECTIONS.replace(
            "match map.get(counts, key):",
            "let old = map.remove(counts, key)\n        match map.get(counts, key):",
        ),
        "during iteration",
    );
    rejects(
        &STRING.replace(
            "if byte == 10:",
            "let n = try string.append(message, \"!\")\n        if byte == 10:",
        ),
        "during iteration",
    );
}

#[test]
fn file_capabilities_cannot_be_duplicated_or_abandoned() {
    for (s, reason) in [
        (
            "let file = try fs.open_read(\"a\")\nreturn ok(1)",
            "unclosed File",
        ),
        (
            "let file = try fs.open_read(\"a\")\nlet n = try fs.close(file)\nreturn ok(n)",
            "requires move",
        ),
        (
            "let file = try fs.open_read(\"a\")\nlet n = try fs.close(move file)\nlet k = try fs.close(move file)\nreturn ok(n)",
            "use after move",
        ),
        (
            "let file = try fs.open_read(\"a\")\nlet out = move file\nlet n = try fs.write(out, \"bad\")\nreturn ok(n)",
            "file mode",
        ),
        (
            "let file = try fs.create_new(\"a\")\nvar a = [0]\nlet n = try fs.read_into(file, edit(a))\nreturn ok(n)",
            "file mode",
        ),
        (
            "let file = try fs.create_new(\"a\")\nlet n = try fs.write(file, \"X\")\nlet c = try fs.close(move file)\nreturn ok(n)",
            "unclosed File",
        ),
        (
            "let file = try fs.open_read(\"a\")\nrelease(move file)\nreturn ok(1)",
            "fs.close",
        ),
        (
            "let file = try fs.open_read(\"a\")\nlet c = fs.close(move file)\nreturn ok(1)",
            "unhandled Result",
        ),
    ] {
        rejects(&program(s), reason);
    }
}

#[test]
fn effects_identify_growth_and_report_nonallocating_file_access() {
    let f = Fixture::new();
    let v = f.invoke(COLLECTIONS, &["explain", "--function", "total"], true);
    assert_eq!(
        v["functions"][0]["effects"]["direct"],
        json!(["alloc", "free"])
    );
    assert!(v.to_string().contains("std.vec.reserve"));
    let denied = f.invoke(COLLECTIONS, &["check", "--deny-alloc"], false);
    assert!(denied.to_string().contains("std.vec.new"), "{denied}");
    rejects(
        &COLLECTIONS.replace("effects(alloc, free)", "effects(free)"),
        "hidden allocation",
    );
    rejects(
        &COLLECTIONS.replace("effects(alloc, free)", "effects(alloc)"),
        "requires effect free",
    );
    f.invoke(FILES, &["check", "--deny-alloc"], true);
    assert!(!f.0.join("pair.txt").exists());
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
mod native {
    use super::*;
    fn run(f: &Fixture, src: &str, mode: &str, code: i32, stdout: &[u8]) {
        let r = f.invoke(src, &["build", "--backend", mode], true);
        let out = Command::new(r["binary"].as_str().unwrap())
            .current_dir(&f.0)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{src}\n{mode}");
        assert_eq!(out.stdout, stdout, "{src}\n{mode}");
    }
    fn both(body: &str) {
        for mode in ["direct", "opt"] {
            run(&Fixture::new(), &program(body), mode, 42, b"");
        }
    }

    #[test]
    fn examples_and_exclusive_creation() {
        for mode in ["direct", "opt"] {
            let f = Fixture::new();
            run(&f, COLLECTIONS, mode, 42, b"");
            run(&f, STRING, mode, 42, "🐍 SPython\n".as_bytes());
            run(&f, FILES, mode, 42, b"");
            fs::write(f.0.join("pair.txt"), b"preserve").unwrap();
            run(&f, FILES, mode, 1, b"");
            assert_eq!(fs::read(f.0.join("pair.txt")).unwrap(), b"preserve");
        }
    }

    #[test]
    fn vector_last_use_allows_growth_and_failed_growth_preserves_data() {
        both(
            r#"
let first = try vec.new(system_allocator(3), 0)
var v = move first
defer release(move v)
match vec.push(v, 50):
    case ok(_):
        return ok(1)
    case err(e):
        if e != Bounds:
            return ok(2)
let size = try vec.reserve(v, 1)
let n = try vec.push(v, -7)
let a: view[i32] = vec.view(v)
match get(a, 0):
    case some(x):
        if x != -7:
            return ok(3)
    case none():
        return ok(4)
let cap = try vec.reserve(v, 3)
match vec.reserve(v, 4):
    case ok(_):
        return ok(5)
    case err(e):
        if e != AllocError:
            return ok(6)
if vec.capacity(v) != 3:
    return ok(7)
match vec.get(v, -1):
    case some(_):
        return ok(8)
    case none():
        pass
let changed = try vec.set(v, 0, 42)
match vec.pop(v):
    case some(x):
        if len(v) == 0:
            return ok(x)
        return ok(9)
    case none():
        return ok(10)"#,
        );
    }

    #[test]
    fn full_table_collision_tombstone_update_and_rehash() {
        both(
            r#"
var m = try map.new(system_allocator(), 2)
defer release(move m)
let a = try map.put(m, 0, 7)
let b = try map.put(m, -2, 9)
match map.put(m, 3, 5):
    case ok(_):
        return ok(1)
    case err(_):
        pass
match map.remove(m, 0):
    case none():
        return ok(2)
    case some(old):
        if old != 7:
            return ok(3)
let updated = try map.put(m, -2, 42)
if updated != 1:
    return ok(4)
let reused = try map.put(m, 4, -9)
let cap = try map.reserve(m, 9)
if map.capacity(m) != 9:
    return ok(5)
for key in map.keys(m):
    if key == 4:
        continue
    match map.get(m, key):
        case some(value):
            return ok(value)
        case none():
            return ok(6)
return ok(7)"#,
        );
    }

    #[test]
    fn byte_lengths_nul_and_atomic_utf8_append() {
        both(
            r#"
var s = try string.new(system_allocator(8), 4)
defer release(move s)
let n = try string.append(s, "é\0")
match string.append(s, "🐍"):
    case ok(_):
        return ok(1)
    case err(_):
        pass
if len(s) != 3:
    return ok(2)
let cap = try string.reserve(s, 8)
let more = try string.append(s, "🐍")
if string.equal(s, "é\0🐍"):
    match string.byte_at(s, 1):
        case some(b):
            if b == 169:
                return ok(42)
        case none():
            pass
return ok(3)"#,
        );
    }

    #[test]
    fn failure_branches_and_empty_iteration() {
        both(
            r#"
match map.new(system_allocator(), 2147483647):
    case ok(big):
        release(move big)
        return ok(1)
    case err(problem):
        if problem != AllocError:
            return ok(2)
match vec.new(system_allocator(0), 0):
    case err(_):
        return ok(3)
    case ok(v):
        defer release(move v)
        for item in vec.items(v):
            return ok(4)
        match fs.open_read("missing"):
            case ok(file):
                let c = try fs.close(move file)
                return ok(5)
            case err(e):
                if e == IoError:
                    return ok(42)
                return ok(6)"#,
        );
    }
    #[test]
    fn runtime_rollback_and_reference_map() {
        let f = Fixture::new();
        let bin = f.0.join("runtime-test");
        let compile = Command::new("gcc")
            .args([
                "-std=c11",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Werror",
                "tests/runtime/collections.c",
                "-o",
            ])
            .arg(&bin)
            .status()
            .unwrap();
        assert!(compile.success());
        assert!(Command::new(bin).status().unwrap().success());
    }

    #[test]
    fn nested_iteration_and_early_exit_do_not_invalidate_outer_owner() {
        both(
            r#"
var v = try vec.new(system_allocator(), 2)
defer release(move v)
let one = try vec.push(v, 20)
let two = try vec.push(v, 22)
var sum = 0
for a in vec.items(v):
    for b in vec.items(v):
        if b == a:
            continue
        sum = try checked_add(sum, b)
        break
let room = try vec.reserve(v, 3)
return ok(sum)"#,
        );
    }

    #[test]
    fn moved_file_keeps_offset_and_dynamic_string_writes_exact_bytes() {
        let source = program(
            r#"
var s = try string.new(system_allocator(), 2)
defer release(move s)
let n = try string.append(s, "A\0")
let out = try fs.create_new("bytes")
match fs.write_string(out, s):
    case ok(count):
        let c = try fs.close(move out)
        if count != 2:
            return ok(1)
    case err(e):
        let c = try fs.close(move out)
        return err(e)
let file = try fs.open_read("bytes")
var a = [0]
match fs.read_into(file, edit(a)):
    case ok(_):
        pass
    case err(e):
        let c = try fs.close(move file)
        return err(e)
let reader = move file
var b = [9]
match fs.read_into(reader, edit(b)):
    case ok(_):
        pass
    case err(e):
        let c = try fs.close(move reader)
        return err(e)
match fs.read_into(reader, edit(b)):
    case ok(eof):
        let c = try fs.close(move reader)
        if eof == 0:
            if a[0] == 65:
                if b[0] == 0:
                    return ok(42)
        return ok(2)
    case err(e):
        let c = try fs.close(move reader)
        return err(e)"#,
        );
        for mode in ["direct", "opt"] {
            let f = Fixture::new();
            run(&f, &source, mode, 42, b"");
            assert_eq!(fs::read(f.0.join("bytes")).unwrap(), b"A\0");
        }
    }
}
