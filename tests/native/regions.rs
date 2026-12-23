//! Cross-pass tests for regions, inferred effects and read-only reports.
use super::*;
use serde_json::json;
const ARENA: &str = include_str!("../../examples/arena.spy");
const CUSTOM: &str = include_str!("../../examples/custom.spy");
const INLINE: &str = include_str!("../../examples/inline_arena.spy");
const HIDDEN: &str = include_str!("../../examples/hidden.spy");

fn rejects(f: &Fixture, src: &str, reason: &str) {
    let e = f.invoke(src, &["build"], false);
    assert!(
        e["message"].as_str().unwrap().contains(reason),
        "{src}\n{e}"
    );
    assert!(!f.0.join("build").exists());
}

#[test]
fn rejects_live_generation_reset_and_escape() {
    let f = Fixture::new();
    for (replacement, reason) in [
        ("reset(pool)\n    release(move first)", "live region owner"),
        (
            "let transfer = move first\n    reset(pool)\n    release(move transfer)",
            "live region owner",
        ),
        ("defer release(move first)", "live region owner"),
        (
            "if first[0] > 0:\n        release(move first)",
            "live region owner",
        ),
        (
            "let v = view(first)\n    release(move first)\n    reset(pool)\n    let stale = v[0]",
            "borrowed",
        ),
        (
            "release(move first)\n    reset(pool)\n    let stale = len(first)",
            "use after move",
        ),
        ("let inner = arena(move first)", "cannot back another arena"),
    ] {
        rejects(
            &f,
            &ARENA.replace("release(move first)", replacement),
            reason,
        );
    }
    rejects(
        &f,
        &INLINE.replace("data[0] = 42", "storage[0] = 42"),
        "borrowed",
    );
    rejects(
        &f,
        &INLINE.replace("release(move data)", "release(move pool)"),
        "live region owner",
    );
    rejects(
        &f,
        &INLINE.replace("return storage[0]", "return arena_used(pool)"),
        "use after move",
    );
    let escape = "def bad(backing: Buffer[i32]) -> Buffer[i32]:
    let pool = arena(move backing)
    match buffer_zeroed(pool, 1):
        case ok(b):
            return move b
        case err(_):
            return move backing
def main() -> i32:
    return 0";
    rejects(&f, escape, "region owner cannot escape");
    let pass = "def consume(b: Buffer[i32]) -> unit:\n    release(move b)\n";
    rejects(
        &f,
        &(pass.to_owned() + &INLINE.replace("release(move data)", "consume(move data)")),
        "region owner cannot escape",
    );
}

#[test]
fn effect_bounds_include_calls_defer_and_policy() {
    let f = Fixture::new();
    rejects(&f, HIDDEN, "hidden allocation");
    rejects(
        &f,
        &ARENA.replace("effects(alloc, free)", "effects(alloc)"),
        "requires effect free",
    );
    let impure = CUSTOM.replace("effects()", "effects(io)");
    rejects(&f, &impure, "call to place requires effect io");
    // Even if the caller permits IO, the allocator protocol forbids it.
    rejects(
        &f,
        &impure.replace("effects(alloc, free)", "effects(alloc, free, io)"),
        "allocator policy",
    );
    rejects(
        &f,
        &CUSTOM.replace("capacity: i32", "capacity: bool"),
        "placement requires",
    );
    rejects(
        &f,
        &CUSTOM.replace("effects(alloc, free)", ""),
        "public functions require",
    );
    rejects(
        &f,
        &CUSTOM.replace("effects()", "effects(foo)"),
        "unknown effect",
    );
    rejects(
        &f,
        &CUSTOM.replace("effects()", "effects(io, io)"),
        "duplicate effect",
    );
    let conservative = "def helper() -> i32 effects(block, io):\n    return 42\ndef main() -> i32 effects(io):\n    return helper()";
    rejects(&f, conservative, "requires effect block");
    let cleanup = "def clean(a: Allocator) -> unit:
    match buffer_zeroed(a, 1):
        case ok(x):
            release(move x)
        case err(_):
            pass
def wrap(a: Allocator) -> unit:
    defer clean(a)
def main() -> i32 effects():
    wrap(system_allocator())
    return 0";
    rejects(&f, cleanup, "main -> wrap -> clean -> buffer_zeroed");
    let inferred = cleanup.replace(" effects()", "");
    let report = f.invoke(&inferred, &["explain", "--function", "main"], true);
    assert_eq!(
        report["functions"][0]["allocation_path"],
        json!(["main", "wrap", "clean", "buffer_zeroed"])
    );
    let e = f.invoke(&inferred, &["build", "--deny-alloc"], false);
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("main -> wrap -> clean")
    );
    assert!(!f.0.join("build").exists());
    f.invoke(ANSWER, &["check", "--deny-alloc"], true);
}

#[test]
fn explanation_distinguishes_observed_and_published_effects() {
    let f = Fixture::new();
    let src = "pub def helper() -> i32 effects(alloc, io):\n    return 42\ndef main() -> i32:\n    return helper()";
    let report = f.invoke(
        src,
        &["explain", "--target", "aarch64", "--backend", "opt"],
        true,
    );
    assert_eq!(report["target"], "aarch64");
    assert_eq!(report["revision"].as_str().unwrap().len(), 64);
    let fun = &report["functions"];
    assert_eq!(fun[0]["effects"]["observed"], json!([]));
    assert_eq!(fun[0]["effects"]["published"], json!(["alloc", "io"]));
    assert!(fun[1]["effects"]["declared"].is_null());
    assert_eq!(fun[1]["effects"]["required"], json!(["alloc", "io"]));
    assert_eq!(fun[1]["evidence"][0]["callee"]["name"], "helper");
    let changed = f.invoke(&src.replace("alloc, io", "io"), &["explain"], true);
    assert_ne!(changed["revision"], report["revision"]);
    assert_eq!(changed["functions"][1]["allocation_path"], json!([]));
    f.invoke(src, &["explain", "--function", "missing"], false);
    f.invoke(HIDDEN, &["explain"], false);
    let report = f.invoke(ARENA, &["explain", "--function", "work"], true);
    let rows = report["functions"][0]["evidence"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["deferred"] == true && r["effect"] == "free")
    );
    assert!(rows.iter().any(|r| r["line"] == 3
        && r["kind"] == "runtime"
        && r["detail"].as_str().unwrap().contains("16 payload bytes")));
    let out = Command::new(SPY)
        .current_dir(&f.0)
        .args(["explain", "input.spy", "--function", "main"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("main -> work -> buffer_zeroed")
    );
    assert!(!f.0.join("build").exists());
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn run(f: &Fixture, src: &str, expected: i32) {
    for backend in ["direct", "opt"] {
        let report = f.invoke(src, &["build", "--backend", backend], true);
        let status = Command::new(report["binary"].as_str().unwrap())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(expected), "{src} {backend}");
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn arena_limits_zeroing_and_placement_guards() {
    let f = Fixture::new();
    run(&f, ARENA, 42);
    run(&f, CUSTOM, 42);
    run(&f, INLINE, 42);
    run(&f, &ARENA.replace("reset(pool)", "pass"), 1);
    run(
        &f,
        &ARENA
            .replace("pool, 4", "pool, -1")
            .replace("first[0] = 99", "pass")
            .replace("second[0] == 0", "True"),
        1,
    );
    for offset in ["-1", "2147483647", "6"] {
        run(
            &f,
            &CUSTOM.replace(
                "return 1\n    return used",
                &format!("return {offset}\n    return used"),
            ),
            1,
        );
    }
    let retry = "def choose(used: i32, capacity: i32, n: i32) -> i32 effects():
    if n == 2:
        return 0
    return used
def main() -> i32:
    var a = [99, 99, 99, 99]
    let pool = custom_allocator(edit(a), choose)
    defer release(move pool)
    match buffer_zeroed(pool, 1):
        case err(_):
            return 1
        case ok(x):
            var b = move x
            defer release(move b)
            b[0] = 42
            match buffer_zeroed(pool, 2):
                case ok(y):
                    release(move y)
                    return 2
                case err(_):
                    if arena_used(pool) == 1:
                        return b[0]
                    return 3";
    run(&f, retry, 42);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn deferred_reset_and_empty_generation() {
    let f = Fixture::new();
    let src = "def main() -> i32:
    var a = [1, 2, 3]
    let pool = arena(edit(a))
    defer release(move pool)
    for i in 0..3:
        defer reset(pool)
        match buffer_zeroed(pool, 3):
            case ok(x):
                defer release(move x)
                continue
            case err(_):
                return 1
    match buffer_zeroed(pool, 0):
        case ok(z):
            defer release(move z)
            if arena_used(pool) == 0:
                return 42
            return 2
        case err(_):
            return 3";
    run(&f, src, 42);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn independent_children_and_inline_subrange() {
    let f = Fixture::new();
    let src = "def peek(v: view[i32]) -> i32 effects():
    match get(v, 0):
        case some(value):
            return value
        case none():
            return 1
def main() -> i32:
    var a = [6, 7, 8, 9]
    let pool = arena(edit(a, 1, 3))
    if arena_capacity(pool) != 2:
        release(move pool)
        return 1
    match buffer_zeroed(pool, 1):
        case err(_):
            release(move pool)
            return 2
        case ok(x):
            var first = move x
            first[0] = 42
            match buffer_zeroed(pool, 1):
                case err(_):
                    release(move first)
                    release(move pool)
                    return 3
                case ok(y):
                    let answer = peek(view(first))
                    release(move first)
                    release(move y)
                    release(move pool)
                    if a[0] == 6:
                        if a[1] == 42:
                            if a[2] == 0:
                                if a[3] == 9:
                                    return answer
                    return 4";
    run(&f, src, 42);
}

#[test]
fn policy_checked_even_without_requests_and_inline_allocations_are_effectful() {
    let f = Fixture::new();
    let unused = "def main() -> i32:
    var a = [1, 2]
    let pool = custom_allocator(edit(a), place)
    release(move pool)
    return 0
def place(used: i32, cap: i32, count: i32) -> i32:
    return helper()
def helper() -> i32 effects(io):
    return 0";
    rejects(&f, unused, "allocator policy");
    rejects(
        &f,
        &INLINE.replace("effects(alloc, free)", "effects(free)"),
        "hidden allocation",
    );
    f.invoke(INLINE, &["check", "--deny-alloc"], false);
    let summary = f.invoke(INLINE, &["explain"], true);
    assert_eq!(
        summary["functions"][0]["allocation_path"],
        json!(["main", "arena allocation"])
    );
    let no_requests = unused.replace("effects(io)", "effects()");
    f.invoke(&no_requests, &["check", "--deny-alloc"], true);
}
