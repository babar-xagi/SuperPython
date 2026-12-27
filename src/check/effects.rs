//! Infer private bounds in callee-first order over the already checked DAG.
//! A declaration is the contract callers see, even when its body is narrower.
use super::*;
use Inst::*;

pub fn direct(inst: &Inst) -> Option<&'static str> {
    match inst {
        Allocate(..) | Bump { .. } => Some("alloc"),
        RegionStorage(_, _, _, _, Some(_), _) | Release(_) | Retire(_) | Reset(..) => Some("free"),
        _ => None,
    }
}

impl Unit {
    pub fn published(&self) -> &Effects {
        self.declared.as_ref().unwrap_or(&self.required)
    }
}

pub fn index(units: &[Unit]) -> HashMap<&str, &Unit> {
    units.iter().map(|u| (u.name.as_str(), u)).collect()
}

pub fn allocation_path(units: &HashMap<&str, &Unit>, start: &str) -> Vec<String> {
    if let Some(f) = crate::library::lookup(start) {
        return vec![f.qualified()];
    }
    let mut path = vec![start.to_owned()];
    // The call graph has passed cycle checking. Stop at a conservative
    // declaration if there is no actual allocation behind that bound.
    while let Some(u) = units.get(path.last().unwrap().as_str()) {
        if let Some(inst) = u.code.iter().find(|i| direct(i) == Some("alloc")) {
            path.push(
                if matches!(inst, Bump { .. }) {
                    "arena allocation"
                } else {
                    "buffer_zeroed"
                }
                .into(),
            );
            break;
        }
        if let Some(f) = u.code.iter().find_map(|i| match i {
            Call(_, name, ..) => {
                crate::library::lookup(name).filter(|f| f.effects().contains("alloc"))
            }
            _ => None,
        }) {
            path.push(f.qualified());
            break;
        }
        let next = u.code.iter().find_map(|i| {
            if let Call(_, name, ..) = i {
                units.get(name.as_str()).filter(|v| {
                    v.published().contains("alloc")
                        && (!u.observed.contains("alloc") || v.observed.contains("alloc"))
                })
            } else {
                None
            }
        });
        if let Some(next) = next {
            path.push(next.name.clone());
        } else {
            path.push("declared alloc bound".into());
            break;
        }
    }
    path
}

pub(super) fn verify(units: &mut [Unit], order: Vec<usize>) -> Checked<()> {
    let mut summaries = HashMap::<String, (Effects, Effects)>::new();
    for f in crate::library::FUNCTIONS {
        summaries.insert(f.symbol(), (f.effects(), f.effects()));
    }
    for idx in order {
        let u = &units[idx];
        let mut body_effects = Effects::new();
        let mut required_effects = Effects::new();
        for (pc, (inst, pos)) in u.code.iter().zip(&u.positions).enumerate() {
            let (observed, required, via) = if let Call(_, name, ..) = inst {
                let (body, bound) = &summaries[name];
                let label = crate::library::lookup(name)
                    .map(|f| f.qualified())
                    .unwrap_or_else(|| name.clone());
                (body.clone(), bound.clone(), format!("call to {label}"))
            } else if let Some(effect) = direct(inst) {
                let set = Effects::from([effect.to_string()]);
                (set.clone(), set, "direct operation".into())
            } else {
                continue;
            };
            if u.cleanup_sites.contains(&pc) && required.contains("block") {
                return Err(
                    pos.error("deferred cleanup cannot call a potentially blocking function")
                );
            }
            if let Some(allowed) = &u.declared
                && let Some(e) = required.difference(allowed).next()
            {
                let reason = if e == "alloc" {
                    "hidden allocation"
                } else {
                    "undeclared effect"
                };
                let chain = match (e.as_str(), inst) {
                    ("alloc", Call(_, name, ..)) => format!(
                        " ({} -> {})",
                        u.name,
                        allocation_path(&index(units), name).join(" -> ")
                    ),
                    _ => String::new(),
                };
                return Err(pos.error(format!(
                    "{reason} in {}: {via} requires effect {e}{chain}",
                    u.name
                )));
            }
            body_effects.extend(observed);
            required_effects.extend(required);
        }
        let u = &mut units[idx];
        u.observed = body_effects;
        u.required = required_effects;
        summaries.insert(u.name.clone(), (u.observed.clone(), u.published().clone()));
    }
    // Policies can only participate in the allocator protocol if their
    // complete call graph is effect-free, even on unused arena paths.
    for u in units {
        for (inst, pos) in u.code.iter().zip(&u.positions) {
            if let Arena {
                policy: Some(name), ..
            } = inst
                && !summaries[name].1.is_empty()
            {
                return Err(pos.error(format!("allocator policy {name} must have effects()")));
            }
        }
    }
    Ok(())
}
