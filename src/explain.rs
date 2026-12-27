//! Render facts from the checked units. Never link, run the program or
//! call a placement function to produce an explanation.
use crate::Cli;
use crate::check::{Event, Inst::*, Unit, effects};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub fn report(
    units: &[Unit],
    cli: &Cli,
    project: &crate::parser::Project,
) -> Result<Value, String> {
    let mut hash = Sha256::new();
    let mut sources = Vec::new();
    for file in &project.files {
        if project.files.len() > 1 {
            hash.update(file.path.as_os_str().as_encoded_bytes());
            hash.update([0]);
            hash.update((file.text.len() as u64).to_le_bytes());
        }
        hash.update(file.text.as_bytes());
        sources.push(file.text.lines().collect::<Vec<_>>());
    }
    let names = &project.catalog.names;
    let by_name = effects::index(units);
    let mut functions = Vec::new();
    for u in units.iter().filter(|u| {
        cli.function.as_ref().is_none_or(|n| {
            n == &u.name
                || n == &names[&u.name]
                || names[&u.name]
                    .split_once('[')
                    .is_some_and(|(base, _)| base == n)
        })
    }) {
        let lines = &sources[u.at.file];
        let constants: HashMap<_, _> = u
            .code
            .iter()
            .filter_map(|inst| match inst {
                Const(d, n, _) => Some((*d, *n)),
                _ => None,
            })
            .collect();
        let size = |n: &usize| match constants.get(n) {
            Some(count) if *count >= 0 => format!("{} payload bytes", i64::from(*count) * 4),
            Some(_) => "an invalid negative count".into(),
            None => format!("4 × slot {n} payload bytes"),
        };
        let mut evidence = Vec::new();
        let mut direct = crate::syntax::Effects::new();
        for (pc, (inst, pos)) in u.code.iter().zip(&u.positions).enumerate() {
            let effect = effects::direct(inst);
            if let Some(e) = effect {
                direct.insert(e.to_owned());
            }
            let mut callee = None;
            let (kind, description) = match inst {
                Array(_, items) => (
                    "static",
                    format!("Inline array of {} elements", items.len()),
                ),
                Allocate(_, _, n) => (
                    "runtime",
                    format!(
                        "System allocation requests {}, may return AllocError",
                        size(n)
                    ),
                ),
                Arena {
                    id,
                    policy,
                    borrowed,
                    ..
                } => (
                    "static",
                    format!(
                        "Arena {id} {}, placement by {}",
                        if *borrowed {
                            "borrows inline storage"
                        } else {
                            "owns its backing buffer"
                        },
                        policy.as_deref().unwrap_or("bump cursor")
                    ),
                ),
                Bump { count, .. } => (
                    "runtime",
                    format!(
                        "Arena requests {}, validates placement and capacity or returns AllocError",
                        size(count)
                    ),
                ),
                Reset(id, _) => (
                    "static",
                    format!("Reset arena {id} with no live dependent owners"),
                ),
                Retire(_) => (
                    "static",
                    "Release region owner, preserve backing storage".into(),
                ),
                Release(_) => ("runtime", "Release system backing storage".into()),
                Life(Event::Open(id)) if u.places[*id].owner => (
                    "static",
                    match u.places[*id].resource {
                        Some(r) if r.file() => {
                            format!("File owner {id} must close on every exit")
                        }
                        Some(kind) => {
                            format!("{kind} owner {id} must transfer or release on every exit")
                        }
                        None => format!("Owner {id} must transfer or release on every exit"),
                    },
                ),
                Life(Event::Open(id)) if u.places[*id].parent.is_some() => (
                    "static",
                    format!(
                        "{} loan {id} from root {}",
                        if u.places[*id].exclusive {
                            "Exclusive"
                        } else {
                            "Shared"
                        },
                        u.places[*id].root
                    ),
                ),
                Life(Event::Finish(id)) => ("static", format!("Consume deferred owner {id}")),
                Life(Event::Move(id)) => ("static", format!("Consume owner {id}")),
                Life(Event::Lock(id)) => {
                    ("static", format!("Reserve owner {id} for deferred cleanup"))
                }
                Load(..) | Store(..) | Slice(..) => {
                    ("static", "Bounds verified on reachable paths".into())
                }
                Get(..) => ("runtime", "Bounds check returns none on a miss".into()),
                CheckedMath(_, op, ..) => (
                    "runtime",
                    format!("Checked {op:?} may return {:?}", op.error()),
                ),
                Text(_, s) => (
                    "static",
                    format!("{} UTF-8 bytes in read-only storage", s.len()),
                ),
                StorageWords(..) => ("runtime", "Check capacity and region word count".into()),
                RegionStorage(_, _, _, _, old, kind) => (
                    "runtime",
                    if old.is_some() {
                        "Reserve in original region or return AllocError, retain old extent until reset".into()
                    } else {
                        format!(
                            "Create {} with a stack header and arena backing",
                            if let crate::syntax::Type::Handle(k) = kind {
                                k.to_string()
                            } else {
                                unreachable!()
                            }
                        )
                    },
                ),
                HandleValid(..) => ("runtime", "Acquire a linear owner only on success".into()),
                TextValid(..) => (
                    "runtime",
                    "Invalid byte range or UTF-8 boundary returns Bounds".into(),
                ),
                Binary(_, op, a, _)
                    if op.precedence() > 1 && u.numbers.get(a).is_some_and(|n| n.float()) =>
                {
                    (
                        "runtime",
                        "Floating arithmetic may produce infinity or NaN".into(),
                    )
                }
                Binary(_, op, ..) if op.precedence() > 1 => {
                    ("static", "Overflow ruled out on reachable paths".into())
                }
                Aggregate(d, _) => {
                    let crate::syntax::Type::Data(id) = u.data[d] else {
                        unreachable!()
                    };
                    (
                        "static",
                        format!(
                            "Construct inline {} with no allocation",
                            project.catalog.layouts[id].name
                        ),
                    )
                }
                Project(_, _, i, _) => ("static", format!("Read inline cell {i}")),
                Update(_, i, _) => ("static", format!("Write mutable field {i}")),
                Call(_, name, ..) if let Some(f) = crate::library::lookup(name) => {
                    let effects = f.effects();
                    direct.extend(effects.iter().cloned());
                    callee = Some(
                        json!({"name":f.qualified(),"effects":effects,"source":"standard library"}),
                    );
                    let mut detail = if effects.is_empty() {
                        format!("Call {} without allocation", f.qualified())
                    } else {
                        format!(
                            "Call {} with effects({})",
                            f.qualified(),
                            effects.into_iter().collect::<Vec<_>>().join(", ")
                        )
                    };
                    use crate::syntax::{Resource, Type};
                    match f.result {
                        Type::Result(_, err) => {
                            detail.push_str(&format!(", failure returns {err:?}"))
                        }
                        Type::Handle(Resource::File | Resource::Writer) => {
                            detail.push_str(", open may return IoError")
                        }
                        Type::Handle(_) => detail.push_str(", creation may return AllocError"),
                        Type::Option(_) => detail.push_str(", missing item returns none"),
                        _ => {}
                    }
                    ("runtime", detail)
                }
                Call(_, name, ..) => {
                    let target = by_name[name.as_str()];
                    callee = Some(
                        json!({"name":names[name],"source":project.files[target.at.file].path,"line":target.at.line,"effects":target.published()}),
                    );
                    (
                        "static",
                        format!(
                            "Call {} with effects({})",
                            names[name],
                            join(target.published())
                        ),
                    )
                }
                Jz(_, label) => (
                    "static",
                    format!("Branch to label {label} on false or absent tag"),
                ),
                Jump(label) => ("static", format!("Jump to label {label}")),
                Label(label) => ("static", format!("Label {label}")),
                Ret(_) => ("static", "Return after required cleanup".into()),
                _ => continue,
            };
            let text = lines[pos.line - 1];
            evidence.push(json!({"pc":pc,"line":pos.line,"column":pos.column,"source_line":text.trim(),
                "end_column":text.len()+1,
                "kind":kind,"detail":description,"effect":effect,"callee":callee,"deferred":u.cleanup_sites.contains(&pc)}));
        }
        let path = if u.required.contains("alloc") {
            effects::allocation_path(&by_name, &u.name)
                .into_iter()
                .map(|n| names.get(&n).cloned().unwrap_or(n))
                .collect()
        } else {
            Vec::new()
        };
        let branches = u
            .code
            .iter()
            .filter_map(|inst| match inst {
                Jz(_, label) => Some(label),
                _ => None,
            })
            .count();
        functions.push(json!({"name":names[&u.name],"symbol":u.name,"source":project.files[u.at.file].path,"borrows":u.origins,"line":u.at.line,"header":lines[u.at.line-1].trim(),"public":u.public,
            "effects":{"declared":u.declared,"direct":direct,"observed":u.observed,"required":u.required,"published":u.published()},
            "allocation_path":path,"branches":branches,"evidence":evidence}));
    }
    if functions.is_empty() {
        return Err(format!(
            "unknown function {}",
            cli.function.as_deref().unwrap_or_default()
        ));
    }
    Ok(
        json!({"ok":true,"source":cli.source,"revision":format!("{:x}",hash.finalize()),
        "target":cli.target,"backend":cli.backend,"profile":"rust-preview","functions":functions,
        "trusted":["Linux mapping and release contracts","native toolchain"],
        "unknown":["peak physical memory","execution time","termination"],"proof":"not requested"}),
    )
}

fn join(set: &crate::syntax::Effects) -> String {
    set.iter().cloned().collect::<Vec<_>>().join(", ")
}

pub fn print(report: &Value) {
    for f in report["functions"].as_array().unwrap() {
        println!(
            "{} [{}] {}",
            f["name"].as_str().unwrap(),
            f["source"].as_str().unwrap(),
            f["header"].as_str().unwrap()
        );
        if !f["borrows"].as_array().unwrap().is_empty() {
            println!("  Returned view depends on {}", f["borrows"]);
        }
        let effects = &f["effects"];
        let origin = if effects["declared"].is_null() {
            "inferred"
        } else {
            "declared"
        };
        println!(
            "  Effects ({origin}) {}   Body {}   Required {}",
            effects["published"], effects["observed"], effects["required"]
        );
        if !f["allocation_path"].as_array().unwrap().is_empty() {
            println!(
                "  Allocation path {}",
                f["allocation_path"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join(" -> ")
            );
        }
        for e in f["evidence"].as_array().unwrap() {
            let cleanup = if e["deferred"] == true {
                "[defer] "
            } else {
                ""
            };
            println!(
                "  {}:{}  [{}] {cleanup}{}  | {}",
                e["line"],
                e["column"],
                e["kind"].as_str().unwrap(),
                e["detail"].as_str().unwrap(),
                e["source_line"].as_str().unwrap()
            );
        }
    }
    println!(
        "Trusted assumptions {}\nUnknown {}\nOptional proof not requested",
        report["trusted"], report["unknown"]
    );
}
