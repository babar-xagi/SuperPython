//! Render facts from the checked units. Never link, run the program or
//! call a placement function to produce an explanation.
use crate::Cli;
use crate::check::{Event, Inst::*, Unit, effects};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub fn report(units: &[Unit], cli: &Cli, source: &str) -> Result<Value, String> {
    let lines = source.lines().collect::<Vec<_>>();
    let by_name = effects::index(units);
    let mut functions = Vec::new();
    for u in units
        .iter()
        .filter(|u| cli.function.as_ref().is_none_or(|n| n == &u.name))
    {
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
        let mut direct = std::collections::BTreeSet::new();
        for (pc, (inst, pos)) in u.code.iter().zip(&u.positions).enumerate() {
            let effect = effects::direct(inst);
            if let Some(e) = effect {
                direct.insert(e);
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
                    format!("Owner {id} must transfer or release on every exit"),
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
                Binary(_, op, ..) if op.precedence() > 1 => {
                    ("static", "Overflow ruled out on reachable paths".into())
                }
                Call(_, name, ..) => {
                    let target = by_name[name.as_str()];
                    callee = Some(
                        json!({"name":name,"line":target.at.line,"effects":target.published()}),
                    );
                    (
                        "static",
                        format!("Call {name} with effects({})", join(target.published())),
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
        functions.push(json!({"name":u.name,"line":u.at.line,"header":lines[u.at.line-1].trim(),"public":u.public,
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
        json!({"ok":true,"source":cli.source,"revision":format!("{:x}",Sha256::digest(source.as_bytes())),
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
        println!("{}", f["header"].as_str().unwrap());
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
