//! Display actual resolved symbols, including monomorphized calls and
//! placement policies that are referenced without allocating anything.
use crate::{check::Unit, parser::Project};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn report(project: &Project, units: &[Unit]) -> Value {
    let display = |symbol: &str| {
        project
            .catalog
            .names
            .get(symbol)
            .cloned()
            .or_else(|| crate::library::lookup(symbol).map(|f| f.qualified()))
            .unwrap_or_else(|| symbol.to_owned())
    };
    let mut modules = BTreeMap::new();
    for (i, file) in project.files.iter().enumerate() {
        modules.insert(
            file.path.display().to_string(),
            project.imports.get(&i).cloned().unwrap_or_default(),
        );
    }
    let mut functions = BTreeMap::new();
    let mut clients: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for u in units {
        let name = display(&u.name);
        let mut calls = BTreeSet::new();
        let mut policies = BTreeSet::new();
        for (target, policy) in u.dependencies() {
            let destination = display(target);
            clients
                .entry(destination.clone())
                .or_default()
                .insert(name.clone());
            if policy {
                policies.insert(destination);
            } else {
                calls.insert(destination);
            }
        }
        functions.insert(
            name,
            json!({"source":project.files[u.at.file].path,"calls":calls,
            "policies":policies,"effects":u.published()}),
        );
    }
    json!({"ok":true,"modules":modules,"functions":functions,"dependents":clients})
}
