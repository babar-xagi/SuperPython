//! Exercise the public CLI. The same fixtures cover the parser, analysis,
//! native ABI, cross-file resolution and ownership rules together.
use super::*;
use serde_json::json;

const MODULE: &str = include_str!("../../examples/modules/main.spy");
const LIB: &str = include_str!("../../examples/modules/lib/readings.spy");
const GENERIC: &str = include_str!("../../examples/generics.spy");
const ORIGINS: &str = include_str!("../../examples/origins.spy");
const PACKET: &str = include_str!("../../examples/packet.spy");

fn library(f: &Fixture) {
    fs::create_dir(f.0.join("lib")).unwrap();
    fs::write(f.0.join("lib/readings.spy"), LIB).unwrap();
}
fn rejects(f: &Fixture, source: &str, reason: &str) {
    let e = f.invoke(source, &["build"], false);
    assert!(
        e["message"].as_str().unwrap().contains(reason),
        "{source}\n{e}"
    );
    assert!(!f.0.join("build").exists());
}

#[test]
fn private_names_and_module_boundaries() {
    let f = Fixture::new();
    library(&f);
    rejects(
        &f,
        &MODULE.replace("sensor.measure", "sensor.sample"),
        "private",
    );
    rejects(
        &f,
        &MODULE.replace("import select", "import sample"),
        "private",
    );
    rejects(
        &f,
        &MODULE.replace("as pick", "as sensor"),
        "conflicting import",
    );
    rejects(
        &f,
        &MODULE.replace("lib.readings", "lib.missing"),
        "cannot import",
    );
    rejects(
        &f,
        "import ..outside\ndef main() -> i32:\n    return 0",
        "identifier",
    );
    rejects(
        &f,
        "def main() -> i32:\n    return 0\nimport lib.readings",
        "precede",
    );
    rejects(&f, &LIB.replace("pub struct", "struct"), "private type");
    fs::write(f.0.join("a.spy"), "import b\n").unwrap();
    fs::write(f.0.join("b.spy"), "import a\n").unwrap();
    let root = "import a\ndef main() -> i32:\n    return 0";
    rejects(&f, root, "a.spy -> b.spy -> a.spy");
    fs::write(f.0.join("a.spy"), "def leak() -> i32:\n    return secret()").unwrap();
    let e = f.invoke(
        &format!("{root}\ndef secret() -> i32:\n    return 42"),
        &["check"],
        false,
    );
    assert_eq!(e["source"], "a.spy");
    assert_eq!(e["line"], 2);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("a.spy", f.0.join("alias.spy")).unwrap();
        rejects(&f, &root.replace("import a", "import alias"), "aliases");
        fs::hard_link(f.0.join("a.spy"), f.0.join("another.spy")).unwrap();
        fs::write(f.0.join("a.spy"), "def local() -> i32:\n    return 0").unwrap();
        rejects(&f, &format!("import another\n{root}"), "same file");
    }
}

#[test]
fn report_tracks_imported_contracts_and_specializations() {
    let f = Fixture::new();
    library(&f);
    let args = [
        "explain",
        "--function",
        "lib.readings.select",
        "--source-dir",
        ".",
    ];
    let report = f.invoke(MODULE, &args, true);
    let variants = report["functions"].as_array().unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0]["name"], "lib.readings.select[i32]");
    assert_eq!(variants[1]["name"], "lib.readings.select[bool]");
    assert_eq!(variants[1]["source"], "lib/readings.spy");
    let file = f.0.join("lib/readings.spy");
    fs::write(&file, LIB.replace("return p.y", "return p.x")).unwrap();
    assert_ne!(
        report["revision"],
        f.invoke(MODULE, &args, true)["revision"]
    );
    fs::write(&file, LIB.replace("effects():", "effects(alloc):")).unwrap();
    rejects(&f, MODULE, "hidden allocation");
    fs::write(&file, LIB.replace("return p.y", "return p.invalid")).unwrap();
    let e = f.invoke(MODULE, &["check"], false);
    assert_eq!(e["source"], "lib/readings.spy");
    assert_eq!(e["line"], 12);
}

#[test]
fn nominal_types_and_checked_field_mutation() {
    let f = Fixture::new();
    library(&f);
    for (old, new, reason) in [
        ("var point", "let point", "immutable"),
        ("point.y =", "point.z =", "unknown field"),
        (
            "point.y = pick(True, 42, 7)",
            "point.y = True",
            "field type",
        ),
        ("Point(1, 0)", "Point(True, 0)", "constructor"),
        ("Point(1, 0)", "Point(0)", "constructor"),
        (
            "pick(True, 42, 7)",
            "pick(True, 42, False)",
            "specialization",
        ),
        (
            "case sensor.Reading.Active(_)",
            "case sensor.Reading.Missing",
            "duplicate case",
        ),
        (
            "case sensor.Reading.Active(_)",
            "case sensor.Reading.Active",
            "payload pattern",
        ),
        (
            "case sensor.Reading.Missing",
            "case _",
            "wildcard must be last",
        ),
        (
            "case sensor.Reading.Missing",
            "case sensor.Reading.Unknown",
            "unknown variant",
        ),
    ] {
        rejects(&f, &MODULE.replace(old, new), reason);
    }
    rejects(
        &f,
        MODULE
            .split("        case sensor.Reading.Active")
            .next()
            .unwrap(),
        "non-exhaustive",
    );
    let pair = "struct A:\n    n: i32\nstruct B:\n    n: i32\ndef main() -> i32:\n    let p: A = B(42)\n    return p.n";
    rejects(&f, pair, "constructor");
    rejects(
        &f,
        &pair
            .replace("let p: A = B(42)", "var p = A(42)\n    p.n = 2147483647")
            .replace("return p.n", "return p.n + 1"),
        "overflow",
    );
    rejects(
        &f,
        &pair.replace("n: i32", "n: i32\n    n: i32"),
        "duplicate field",
    );
}

#[test]
fn generic_bodies_are_checked_for_the_full_domain() {
    let f = Fixture::new();
    let root = "def main() -> i32:\n    return 0";
    let bad = "def bad[T: Copy](x: T) -> T:\n    return x + 0";
    rejects(&f, &format!("{bad}\n{root}"), "arithmetic");
    rejects(&f, &GENERIC.replace("T: Copy", "T: Unknown"), "Copy bound");
    rejects(
        &f,
        &GENERIC.replace("Pair[i32]", "Pair[bool]"),
        "constructor",
    );
    rejects(
        &f,
        &GENERIC.replace(
            "let flags = Pair(True, False)",
            "let flags = Choice.Empty()",
        ),
        "ambiguous",
    );
    rejects(
        &f,
        &GENERIC.replace("let flags = Pair(True, False)", "let flags = Pair(True, 1)"),
        "constructor",
    );
    let valid = GENERIC.replace("return Choice.Item(p.right)", "return Choice.Empty()");
    f.invoke(&valid, &["check"], true);
}

#[test]
fn all_return_origins_survive_reborrow_and_forwarding() {
    let f = Fixture::new();
    for (old, new, reason) in [
        ("borrows(left, right)", "", "one inferred"),
        ("borrows(left, right)", "borrows(left)", "exceeds declared"),
        (
            "borrows(left, right)",
            "borrows(right, right)",
            "duplicate borrow",
        ),
        ("borrows(left, right)", "borrows(flag)", "invalid borrow"),
        ("borrows(left, right)", "borrows(missing)", "invalid borrow"),
        (
            "return right",
            "let a = [1]\n    return view(a)",
            "cannot return",
        ),
    ] {
        rejects(&f, &ORIGINS.replace(old, new), reason);
    }
    for name in ["a", "b"] {
        let src = ORIGINS.replace(
            "let saved = get(selected, 0)",
            &format!(
                "let alias = view(selected)\n    {name}[0] = 0\n    let saved = get(alias, 0)"
            ),
        );
        rejects(&f, &src, "borrowed");
    }
    let wrapper = "def forward(a: view[i32], b: view[i32]) -> view[i32] borrows(a):\n    let v = choose(False, a, b)\n    return v";
    rejects(&f, &format!("{ORIGINS}\n{wrapper}"), "exceeds declared");
    let e = f.invoke(ORIGINS, &["explain", "--function", "choose"], true);
    assert_eq!(e["functions"][0]["borrows"], json!(["left", "right"]));
    let subset = ORIGINS
        .replace("borrows(left, right)", "borrows(left)")
        .replace("return right", "return left")
        .replace("let saved =", "b[0] = 10\n    let saved =");
    f.invoke(&subset, &["check"], true);
}

#[test]
fn linear_fields_preserve_provenance_and_cleanup() {
    let f = Fixture::new();
    for (old, new, reason) in [
        ("2, move buffer", "2, buffer", "explicit move"),
        ("move packet", "packet", "requires move"),
        ("next.count", "packet.count", "use after move"),
        ("move next.data", "move packet.data", "use after move"),
        (
            "defer release(move payload)",
            "let lost = move next.data",
            "use after move",
        ),
        ("defer release(move payload)", "pass", "unreleased"),
        (
            "let next = move packet",
            "defer release(move packet.data)\n    let next = move packet",
            "reserved",
        ),
    ] {
        rejects(&f, &PACKET.replace(old, new), reason);
    }
    let src=PACKET.replace("var buffer = try buffer_zeroed(a, 2)","let backing = try buffer_zeroed(a, 2)\n    let pool = arena(move backing)\n    defer release(move pool)\n    var buffer = try buffer_zeroed(pool, 2)");
    f.invoke(&src, &["check"], true);
    rejects(
        &f,
        &src.replace("let next =", "reset(pool)\n    let next ="),
        "live region owner",
    );
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn run(f: &Fixture, src: &str, expected: i32) {
    for mode in ["direct", "opt"] {
        let report = f.invoke(src, &["build", "--backend", mode], true);
        let status = Command::new(report["binary"].as_str().unwrap())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(expected), "{mode} {src}");
    }
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn native_examples_and_dependency_edits() {
    let f = Fixture::new();
    library(&f);
    for src in [MODULE, GENERIC, PACKET, ORIGINS] {
        run(&f, src, 42);
    }
    run(&f, &MODULE.replace("Point(1", "Point(-1"), 1);
    run(&f, &ORIGINS.replace("choose(False", "choose(True"), 10);
    fs::write(
        f.0.join("lib/readings.spy"),
        LIB.replace("return p.y", "return 7"),
    )
    .unwrap();
    run(&f, MODULE, 7);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn structs_cross_register_boundaries_and_copy_independently() {
    let f = Fixture::new();
    let src = "struct Quad:
    x: i32
    y: bool
    z: i32
    w: i32
def choose(a: Quad, b: Quad, flag: bool, v: i32) -> Quad:
    if flag:
        return a
    return b
def main() -> i32:
    let a = Quad(-2147483648, True, 7, 42)
    var b = a
    b.w = 1
    let c = choose(a, b, True, 7)
    if c.x == -2147483648:
        if c.y:
            if c.z == 7:
                return c.w
    return 3";
    run(&f, src, 42);
    run(&f, &src.replace("a, b, True, 7", "a, b, False, 7"), 1);
    run(
        &f,
        "struct Point:\n    x: i32\n    y: i32\ndef main() -> i32:\n    let p = Point(21,21)\n    return p.x + p.y",
        42,
    );
    run(
        &f,
        "def first[T: Copy, U: Copy](x: T, y: U) -> T:\n    return x\ndef main() -> i32:\n    return first(42, False)",
        42,
    );
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn enum_assignment_and_three_way_dispatch() {
    let f = Fixture::new();
    library(&f);
    let src = "from lib.readings import Reading as R
def inspect(r: R) -> i32:
    var answer = 0
    match r:
        case R.Active(flag):
            if flag:
                answer = 42
        case R.Missing:
            answer = 3
        case R.Found(n):
            answer = n
    return answer
def main() -> i32:
    var r = R.Missing()
    r = R.Active(True)
    return inspect(r)";
    run(&f, src, 42);
    run(&f, &src.replace("r = R.Active(True)", "r = R.Found(7)"), 7);
    run(&f, &src.replace("r = R.Active(True)", "pass"), 3);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn partial_moves_keep_other_owner_obligations() {
    let f = Fixture::new();
    let pair = "struct Pair:
    a: Buffer[i32]
    b: Buffer[i32]
def consume(a: Buffer[i32], b: Buffer[i32]) -> i32 effects(free):
    let p = Pair(move a, move b)
    let x = move p.a
    defer release(move p.b)
    release(move x)
    return 42
def main() -> i32:
    let alloc = system_allocator()
    match buffer_zeroed(alloc, 1):
        case ok(x):
            match buffer_zeroed(alloc, 2):
                case ok(y):
                    return consume(move x, move y)
                case err(_):
                    release(move x)
                    return 1
        case err(_):
            return 1";
    rejects(
        &f,
        &pair.replace("defer release(move p.b)", "let q = move p"),
        "use after move",
    );
    rejects(
        &f,
        &pair.replace("defer release(move p.b)", "pass"),
        "unreleased",
    );
    run(&f, pair, 42);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
#[test]
fn nested_imports_are_private_and_share_one_definition() {
    let f = Fixture::new();
    library(&f);
    let module = "import lib.readings\npub def sample() -> i32 effects():\n    return readings.select(True, 42, 1)";
    for name in ["first", "second"] {
        fs::write(f.0.join(format!("{name}.spy")), module).unwrap();
    }
    let root = "import first\nimport second\ndef main() -> i32:\n    if first.sample() == 42:\n        return second.sample()\n    return 1";
    rejects(
        &f,
        &root.replace("second.sample()", "second.select(True, 42, 7)"),
        "private",
    );
    rejects(
        &f,
        &root.replace("if first", "let second = 1\n    if first"),
        "shadows",
    );
    run(&f, root, 42);
}
