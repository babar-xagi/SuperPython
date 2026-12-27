//! Cache only successful function-local proofs. Signatures, the call DAG,
//! published effects and entry-point policy are always checked together.
use super::*;
use crate::cache;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Serialize, Deserialize)]
struct Snapshot<U> {
    context: String,
    entries: HashMap<String, Entry<U>>,
}

#[derive(Serialize, Deserialize)]
struct Entry<U> {
    body: String,
    dependencies: BTreeMap<String, String>,
    unit: U,
}

#[derive(Default)]
pub struct Incremental {
    pub path: Option<PathBuf>,
    pub force: bool,
    context: String,
    interfaces: HashMap<String, String>,
    previous: HashMap<String, Entry<Unit>>,
    bodies: HashMap<String, String>,
    pub checked: Vec<String>,
    pub reused: Vec<String>,
    pub invalidated: BTreeMap<String, String>,
}

impl Incremental {
    pub(super) fn prepare(
        &mut self,
        functions: &[Function],
        catalog: &Catalog,
        signatures: &HashMap<String, Signature>,
    ) {
        let Some(path) = &self.path else { return };
        // Interface changes affect immediate clients. Inferred effects are
        // recomputed over the full graph, even for a cached caller.
        for f in functions {
            self.interfaces.insert(
                f.name.clone(),
                cache::key(&(&signatures[&f.name], &f.effects, f.public)),
            );
        }
        // Layout IDs and overload selection are shared by all units. Include
        // every candidate, even one not selected in the previous build.
        let families: BTreeMap<_, _> = catalog
            .generics
            .iter()
            .map(|(name, variants)| {
                let members = variants
                    .iter()
                    .map(|v| (v, &self.interfaces[v]))
                    .collect::<Vec<_>>();
                (name, (catalog.extended.contains(name), members))
            })
            .collect();
        let constructors: BTreeMap<_, _> = catalog.constructors.iter().collect();
        self.context = cache::key(&(cache::BUILD_ID, &catalog.layouts, constructors, families));
        if !self.force
            && let Some(snapshot) = cache::read::<Snapshot<Unit>>(path)
        {
            if self.context == snapshot.context {
                self.previous = snapshot.entries;
            } else {
                for name in snapshot.entries.into_keys() {
                    self.invalidated
                        .insert(name, "layout or specialization set".into());
                }
            }
        }
    }

    pub(super) fn take(&mut self, f: &Function) -> Option<Unit> {
        self.path.as_ref()?;
        // The resolved tree includes import bindings, scalar widths, all
        // contracts and positions, so diagnostics never cite an old span.
        let body = cache::key(f);
        let record = self.previous.remove(&f.name);
        let reason = if let Some(entry) = record {
            if entry.body != body || entry.unit.name != f.name {
                "definition".to_string()
            } else if let Some((name, _)) = entry
                .dependencies
                .iter()
                .find(|(n, k)| self.interfaces.get(*n) != Some(*k))
            {
                format!("interface {name}")
            } else {
                self.bodies.insert(f.name.clone(), body);
                self.reused.push(f.name.clone());
                return Some(entry.unit);
            }
        } else {
            self.invalidated
                .remove(&f.name)
                .unwrap_or_else(|| "cold".into())
        };
        self.invalidated.insert(f.name.clone(), reason);
        self.bodies.insert(f.name.clone(), body);
        self.checked.push(f.name.clone());
        None
    }

    pub fn publish(&mut self, units: &[Unit]) -> bool {
        let Some(path) = &self.path else { return false };
        self.invalidated
            .retain(|name, _| self.bodies.contains_key(name));
        if self.checked.is_empty() && self.previous.is_empty() {
            return true;
        }
        let entries = units
            .iter()
            .map(|u| {
                let dependencies = u
                    .dependencies()
                    .filter_map(|(name, _)| {
                        self.interfaces
                            .get(name)
                            .map(|key| (name.to_string(), key.clone()))
                    })
                    .collect();
                (
                    u.name.clone(),
                    Entry {
                        body: self.bodies.remove(&u.name).unwrap(),
                        dependencies,
                        unit: u,
                    },
                )
            })
            .collect();
        cache::write(
            path,
            &Snapshot {
                context: self.context.clone(),
                entries,
            },
        )
        .is_ok()
    }
}
