//! SPython compiler. Parsing, checking and emission are entirely in Rust.
mod build;
mod cache;
mod check;
mod diagnostic;
mod emit;
mod explain;
mod graph;
mod lexer;
mod library;
mod numeric;
mod parser;
mod syntax;

use clap::Parser;
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(name = "spy", version, about = "Compile and inspect SPython programs")]
struct Cli {
    #[arg(value_parser=["check","ir","asm","c","build","explain","graph"])]
    command: String,
    #[arg(value_name = "FILE.spy")]
    source: PathBuf,
    #[arg(long,default_value="direct",value_parser=["direct","opt"])]
    backend: String,
    #[arg(long,default_value="x86_64",value_parser=["x86_64","aarch64"])]
    target: String,
    #[arg(long, default_value = "build")]
    out_dir: PathBuf,
    /// Persist checked functions for check. Already enabled for build.
    #[arg(long, conflicts_with = "no_incremental")]
    incremental: bool,
    /// Force a full build, bypassing prior proofs, objects and link results.
    #[arg(long)]
    no_incremental: bool,
    /// Maximum concurrent native tool processes (default up to four).
    #[arg(long,short='j',value_parser=clap::value_parser!(u16).range(1..=64))]
    jobs: Option<u16>,
    /// Root directory for dotted imports (defaults to the entry file's parent).
    #[arg(long)]
    source_dir: Option<PathBuf>,
    /// Restrict explain to a single checked definition.
    #[arg(long)]
    function: Option<String>,
    /// Refuse programs whose entry point requires allocation.
    #[arg(long)]
    deny_alloc: bool,
    /// Include source context and a byte offset in JSON diagnostics.
    #[arg(long)]
    context: bool,
    /// Print one machine-readable report on stdout.
    #[arg(long)]
    json: bool,
}

fn compile(cli: &Cli) -> Result<Value, Value> {
    let failure = |message: String| json!({"ok":false,"message":message,"source":cli.source,"line":null,"column":null});
    if cli.source.extension().is_none_or(|s| s != "spy") {
        return Err(failure(
            "SPython source files must use the .spy extension".into(),
        ));
    }
    let mut project = parser::Project::default();
    project
        .parse(&cli.source, cli.source_dir.as_deref())
        .map_err(|d| diagnostic::render(cli, &project, d))?;
    if cli.function.is_some() && cli.command != "explain" {
        return Err(failure("--function applies to explain".into()));
    }
    let building = cli.command == "build";
    if !building && (cli.no_incremental || cli.jobs.is_some()) {
        return Err(failure("--no-incremental and --jobs apply to build".into()));
    }
    if cli.incremental && !matches!(cli.command.as_str(), "check" | "build") {
        return Err(failure("--incremental applies to check and build".into()));
    }
    let enabled = building || cli.incremental;
    let mut incremental = check::Incremental::default();
    let mut revision = String::new();
    if enabled {
        let entry = cli
            .source
            .canonicalize()
            .map_err(|e| failure(e.to_string()))?;
        let root = cli.source_dir.as_ref().and_then(|p| p.canonicalize().ok());
        let project_id = cache::key(&(
            entry.to_string_lossy(),
            root.as_ref().map(|p| p.to_string_lossy()),
        ));
        let path = cli.out_dir.join(".spy").join(format!("{project_id}.units"));
        // Always resolve imports afresh. The source bytes here are the exact
        // snapshots parsed above, even if an editor saves during the build.
        if building {
            let sources = project
                .files
                .iter()
                .map(|file| {
                    (
                        file.path.to_string_lossy(),
                        cache::digest(file.text.as_bytes()),
                    )
                })
                .collect::<Vec<_>>();
            revision = cache::key(&(
                cache::BUILD_ID,
                &project_id,
                sources,
                &cli.backend,
                &cli.target,
                cli.deny_alloc,
            ));
            if !cli.no_incremental
                && let Some(hit) = build::warm(cli, &revision)
            {
                return Ok(hit);
            }
        }
        incremental.path = Some(path);
        incremental.force = cli.no_incremental;
    }
    let units = check::analyze(&project.functions, &project.catalog, &mut incremental)
        .map_err(|d| diagnostic::render(cli, &project, d))?;
    if cli.deny_alloc
        && units
            .iter()
            .any(|u| u.name == "main" && u.required.contains("alloc"))
    {
        return Err(failure(format!(
            "--deny-alloc: {}",
            check::effects::allocation_path(&check::effects::index(&units), "main")
                .into_iter()
                .map(|s| project.catalog.names.get(&s).cloned().unwrap_or(s))
                .collect::<Vec<_>>()
                .join(" -> ")
        )));
    }
    if cli.command == "graph" {
        return Ok(graph::report(&project, &units));
    }
    if cli.command == "explain" {
        return explain::report(&units, cli, &project).map_err(failure);
    }
    let names: Vec<_> = units.iter().map(|u| &u.name).collect();
    let mut report = json!({"ok":true,"functions":names});
    let mut linked = false;
    match cli.command.as_str() {
        "build" => {
            let info = build::build(&units, cli, &revision).map_err(|e| failure(e.to_string()))?;
            linked = info["linked"].as_bool().unwrap();
            for key in ["binary", "compiled", "reused"] {
                report[key] = info[key].clone();
            }
        }
        "check" => {}
        mode => {
            for unit in &units {
                report["units"][&unit.name] = match mode {
                    "ir" => emit::ir(unit),
                    "asm" => Value::String(emit::asm(unit)),
                    "c" => Value::String(emit::c11(unit)),
                    _ => unreachable!(),
                }
            }
        }
    }
    if enabled {
        let stored = incremental.publish(&units);
        report["incremental"] = json!({"checked":incremental.checked,"reused":incremental.reused,
            "invalidated":incremental.invalidated,"linked":linked,"exact":false,"stored":stored});
    }
    Ok(report)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = compile(&cli);
    let success = result.is_ok();
    let report = result.unwrap_or_else(|err| err);
    if cli.json || cli.command == "graph" && success {
        println!("{report}");
    } else if !success {
        let mut location = report["source"].as_str().unwrap_or_default().to_owned();
        if !report["line"].is_null() {
            location.push_str(&format!(":{}:{}", report["line"], report["column"]));
        }
        eprintln!("{location}: {}", report["message"].as_str().unwrap());
        if let Some(line) = report["context"]["source_line"].as_str() {
            let column = report["context"]["caret_column"].as_u64().unwrap_or(1);
            eprintln!(
                "  | {line}\n  | {}^",
                " ".repeat(column.saturating_sub(1) as usize)
            );
        }
    } else if cli.command == "explain" {
        explain::print(&report);
    } else if let Some(binary) = report["binary"].as_str() {
        println!(
            "Built {binary}\nObjects compiled: {}   Reused: {}",
            report["compiled"].as_array().unwrap().len(),
            report["reused"]
        );
    } else if let Some(units) = report["units"].as_object() {
        for name in report["functions"].as_array().unwrap() {
            let name = name.as_str().unwrap();
            let unit = &units[name];
            println!("{name}");
            if let Some(text) = unit.as_str() {
                print!("{text}")
            } else {
                println!("{unit}")
            }
        }
    } else {
        println!(
            "Checked {} ({} functions)",
            cli.source.display(),
            report["functions"].as_array().unwrap().len()
        )
    }
    if success
        && !cli.json
        && let Some(stats) = report.get("incremental")
    {
        println!(
            "Functions checked: {}   Reused: {}   Linked: {}",
            stats["checked"].as_array().unwrap().len(),
            stats["reused"].as_array().unwrap().len(),
            stats["linked"]
        );
    }
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
