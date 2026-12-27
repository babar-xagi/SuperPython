//! Compare incremental decisions with clean diagnostics and executable results.
use super::*;
use serde_json::json;

const CHECK: &[&str] = &["check", "--incremental"];
const BUILD: &[&str] = &["build", "--backend", "direct"];

#[test]
fn contracts_invalidate_callers_and_failures_do_not_replace_proofs() {
    let f = Fixture::new();
    f.invoke(ANSWER, &["check"], true);
    assert!(!f.0.join("build").exists());
    assert_eq!(f.invoke(ANSWER, CHECK, true)["incremental"]["stored"], true);
    assert_eq!(
        f.invoke(ANSWER, CHECK, true)["incremental"]["checked"],
        json!([])
    );
    let safer = ANSWER.replace("x <= 100", "x <= 99");
    let changed = f.invoke(&safer, CHECK, true);
    assert_eq!(changed["incremental"]["checked"], json!(["double", "main"]));
    assert_eq!(
        changed["incremental"]["invalidated"]["main"],
        "interface double"
    );
    let bad = ANSWER.replace("x <= 100", "x <= 20");
    assert_eq!(
        f.invoke(&bad, CHECK, false),
        f.invoke(&bad, &["check"], false)
    );
    assert_eq!(
        f.invoke(&safer, CHECK, true)["incremental"]["checked"],
        json!([])
    );
}

#[test]
fn imported_bodies_and_policy_edges_are_tracked() {
    let f = Fixture::new();
    let lib = f.0.join("mathlib.spy");
    fs::write(&lib, "pub def value() -> i32 effects():\n    return 41\n").unwrap();
    let src = "import mathlib\ndef main() -> i32:\n    return mathlib.value()\n";
    let graph = f.invoke(src, &["graph"], true);
    assert_eq!(graph, f.invoke(src, &["graph"], true));
    assert_eq!(graph["modules"]["input.spy"], json!(["mathlib.spy"]));
    assert_eq!(
        graph["functions"]["main"]["calls"],
        json!(["mathlib.value"])
    );
    assert_eq!(graph["dependents"]["mathlib.value"], json!(["main"]));
    f.invoke(src, CHECK, true);
    fs::write(&lib, "pub def value() -> i32 effects():\n    return 42\n").unwrap();
    assert_eq!(
        f.invoke(src, CHECK, true)["incremental"]["reused"],
        json!(["main"])
    );
    fs::remove_file(lib).unwrap();
    f.invoke(src, CHECK, false);
    let custom = include_str!("../../examples/custom.spy");
    let graph = f.invoke(custom, &["graph"], true);
    assert_eq!(graph["functions"]["work"]["policies"], json!(["place"]));
    assert_eq!(graph["dependents"]["place"], json!(["work"]));
}

#[test]
fn cached_callers_participate_in_cycle_and_effect_checks() {
    let f = Fixture::new();
    let src = "def main() -> i32:\n    return a()\ndef a() -> i32:\n    return b()\ndef b() -> i32:\n    return 1\n";
    f.invoke(src, CHECK, true);
    let cycle = src.replace("return 1", "return a()");
    assert_eq!(
        f.invoke(&cycle, CHECK, false),
        f.invoke(&cycle, &["check"], false)
    );
    let pure =
        "def main() -> i32 effects():\n    return hidden()\ndef hidden() -> i32:\n    return 42\n";
    f.invoke(pure, CHECK, true);
    let alloc = pure.replace("    return 42", "    match buffer_zeroed(system_allocator(), 1):\n        case ok(buf):\n            release(move buf)\n            return 42\n        case err(_):\n            return 1");
    f.invoke(&alloc.replace(" effects()", ""), &["check"], true);
    assert_eq!(
        f.invoke(&alloc, CHECK, false),
        f.invoke(&alloc, &["check"], false)
    );
}

#[test]
fn unreadable_or_damaged_snapshot_is_a_miss() {
    let f = Fixture::new();
    f.invoke(ANSWER, CHECK, true);
    let path = fs::read_dir(f.0.join("build/.spy"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(path, b"truncated").unwrap();
    let rebuilt = f.invoke(ANSWER, CHECK, true);
    assert_eq!(rebuilt["incremental"]["reused"], json!([]));
    assert_eq!(rebuilt["incremental"]["stored"], true);
    let v = f.invoke(
        ANSWER,
        &["check", "--incremental", "--out-dir", "input.spy"],
        true,
    );
    assert_eq!(v["incremental"]["stored"], false);
}

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
mod native {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn execute(v: &Value) -> i32 {
        Command::new(v["binary"].as_str().unwrap())
            .status()
            .unwrap()
            .code()
            .unwrap()
    }

    #[test]
    fn both_backends_match_clean_serial_builds() {
        let f = Fixture::new();
        for mode in ["direct", "opt"] {
            let args = &["build", "--backend", mode, "-j", "4"];
            let first = f.invoke(ANSWER, args, true);
            assert_eq!(first["incremental"]["linked"], true);
            assert_eq!(execute(&first), 42);
            let warm = f.invoke(ANSWER, args, true);
            assert_eq!(warm["incremental"]["exact"], true);
            assert_eq!(warm["compiled"], json!([]));
            let body = ANSWER.replace("x * 2", "x * 1");
            let edit = f.invoke(&body, args, true);
            assert_eq!(edit["incremental"]["checked"], json!(["double"]));
            assert_eq!(edit["compiled"], json!(["double"]));
            assert_eq!(execute(&edit), 21);
            let contract = body.replace("x <= 100", "x <= 99");
            let proof = f.invoke(&contract, args, true);
            assert_eq!(proof["incremental"]["exact"], false);
            assert_eq!(proof["incremental"]["linked"], false);
            let path = PathBuf::from(proof["binary"].as_str().unwrap());
            let bytes = fs::read(&path).unwrap();
            let clean = f.invoke(
                &contract,
                &[
                    "build",
                    "--backend",
                    mode,
                    "--no-incremental",
                    "--jobs",
                    "1",
                ],
                true,
            );
            assert_eq!(clean["reused"], 0);
            assert_eq!(clean["incremental"]["reused"], json!([]));
            assert_eq!(clean["compiled"], first["compiled"]);
            assert_eq!(bytes, fs::read(path).unwrap());
        }
    }

    #[test]
    fn exact_hits_respect_allocation_policy_and_import_contents() {
        let f = Fixture::new();
        let custom = include_str!("../../examples/custom.spy");
        f.invoke(custom, BUILD, true);
        f.invoke(
            custom,
            &["build", "--backend", "direct", "--deny-alloc"],
            false,
        );
        let src = "import mathlib\ndef main() -> i32:\n    return mathlib.value()\n";
        for n in [41, 42] {
            fs::write(
                f.0.join("mathlib.spy"),
                format!("pub def value() -> i32 effects():\n    return {n}\n"),
            )
            .unwrap();
            assert_eq!(execute(&f.invoke(src, BUILD, true)), n);
        }
    }

    #[test]
    fn damaged_artifacts_recover_without_stale_output() {
        let f = Fixture::new();
        let first = f.invoke(ANSWER, BUILD, true);
        let binary = PathBuf::from(first["binary"].as_str().unwrap());
        let dir = binary.parent().unwrap();
        let object = fs::read_dir(dir.join("objects"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().unwrap() == "o")
            .unwrap();
        fs::write(object, b"bad object").unwrap();
        let rebuilt = f.invoke(ANSWER, BUILD, true);
        assert_eq!(rebuilt["compiled"].as_array().unwrap().len(), 1);
        for path in [binary.clone(), dir.join("link.cache")] {
            fs::write(path, b"bad data").unwrap();
            let v = f.invoke(ANSWER, BUILD, true);
            assert_eq!(v["incremental"]["linked"], true);
            assert_eq!(execute(&v), 42);
        }
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(execute(&f.invoke(ANSWER, BUILD, true)), 42);
    }

    #[test]
    fn concurrent_builds_publish_whole_entries_and_tool_changes_invalidate() {
        let f = Fixture::new();
        fs::write(f.0.join("input.spy"), ANSWER).unwrap();
        let tool = f.0.join("as");
        let wrapper = "#!/bin/sh\nexec /usr/bin/as \"$@\"\n";
        fs::write(&tool, wrapper).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let spawn = || {
            Command::new(SPY)
                .current_dir(&f.0)
                .args(BUILD)
                .args(["input.spy", "--json"])
                .env("PATH", format!("{}:/usr/bin:/bin", f.0.display()))
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        };
        let finish = |child: std::process::Child| {
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{out:?}");
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        };
        for child in [spawn(), spawn()] {
            assert_eq!(execute(&finish(child)), 42);
        }
        assert_eq!(finish(spawn())["incremental"]["exact"], true);
        fs::write(tool, format!("{wrapper}# updated\n")).unwrap();
        assert_eq!(finish(spawn())["reused"], 0);
    }
}

#[test]
fn layouts_and_generic_dependencies_survive_cache_round_trips() {
    let f = Fixture::new();
    let nested = include_str!("../../examples/nested.spy");
    f.invoke(nested, CHECK, true);
    assert_eq!(
        f.invoke(nested, CHECK, true)["incremental"]["checked"],
        json!([])
    );
    let changed = nested.replace("x: T\n    y: T", "y: T\n    x: T");
    let edit = f.invoke(&changed, CHECK, true);
    assert_eq!(edit["incremental"]["reused"], json!([]));
    assert_eq!(
        edit["incremental"]["invalidated"]["main"],
        "layout or specialization set"
    );
    let lib = f.0.join("lib");
    fs::create_dir(&lib).unwrap();
    fs::write(
        lib.join("readings.spy"),
        include_str!("../../examples/modules/lib/readings.spy"),
    )
    .unwrap();
    let src = include_str!("../../examples/modules/main.spy");
    let graph = f.invoke(src, &["graph"], true);
    assert_eq!(
        graph["dependents"]["lib.readings.select[bool]"],
        json!(["main"])
    );
    f.invoke(src, CHECK, true);
    assert_eq!(
        f.invoke(src, CHECK, true)["incremental"]["checked"],
        json!([])
    );
}

#[test]
fn cached_units_preserve_positions_and_ownership_checks() {
    let f = Fixture::new();
    let source = include_str!("../../examples/region_collections.spy");
    f.invoke(source, CHECK, true);
    assert_eq!(
        f.invoke(source, CHECK, true)["incremental"]["checked"],
        json!([])
    );
    let bad = format!("\n{}", source.replace("    defer release(move data)\n", ""));
    assert_eq!(
        f.invoke(&bad, CHECK, false),
        f.invoke(&bad, &["check"], false)
    );
}
