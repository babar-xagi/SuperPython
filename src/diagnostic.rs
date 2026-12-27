//! Render a diagnostic from the analyzed snapshot. Keep traditional JSON
//! stable by adding source context only when a client requests it.
use crate::{Cli, parser::Project, syntax::Diagnostic};
use serde_json::{Value, json};

pub fn render(cli: &Cli, project: &Project, d: Diagnostic) -> Value {
    let source = project.files.get(d.at.file);
    let file = source.map(|f| &f.path).unwrap_or(&cli.source);
    let mut report = json!({
        "ok":false,"source":file,"line":d.at.line,"column":d.at.column,"message":d.message
    });
    if (!cli.json || cli.context)
        && let Some(src) = source
        && let Some(line) = src.text.lines().nth(d.at.line - 1)
    {
        let offset = d.at.column.saturating_sub(1).min(line.len());
        let prefix = line.get(..offset).unwrap_or_default();
        let clean = |s: &str| {
            let mut output = String::new();
            for c in s.chars() {
                if c.is_control() {
                    output.extend(c.escape_default());
                } else {
                    output.push(c);
                }
            }
            output
        };
        report["context"] = json!({
            "source_line":clean(line),
            "caret_column":clean(prefix).chars().count()+1,
            "byte_offset":src.text.split_inclusive('\n').take(d.at.line-1).map(str::len).sum::<usize>()+offset,
        });
    }
    report
}
