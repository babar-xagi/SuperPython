//! Render one checked unit at a time. Presentation and build paths share emitters.
use crate::check::{Inst::*, Unit};
use crate::syntax::Op;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Write;

pub fn ir(unit: &Unit) -> Value {
    Value::Array(
        unit.code
            .iter()
            .map(|inst| match inst {
                Arg(dst, i) => json!(["arg", dst, i]),
                Const(dst, x) => json!(["const", dst, x]),
                Binary(dst, op, a, b) => json!([op.symbol(), dst, a, b]),
                Call(dst, name, args) => {
                    let mut row = vec![json!("call"), json!(dst), json!(name)];
                    row.extend(args.iter().map(|s| json!(s)));
                    Value::Array(row)
                }
                Jz(slot, id) => json!(["jz", slot, id]),
                Label(id) => json!(["label", id]),
                Ret(slot) => json!(["ret", slot]),
            })
            .collect(),
    )
}

fn prototype(name: &str, arity: usize) -> String {
    let args = if arity == 0 {
        "void".to_owned()
    } else {
        (0..arity)
            .map(|i| format!("int p{i}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("int sp_{name}({args})")
}

pub fn c11(unit: &Unit) -> String {
    let mut out = String::from("_Static_assert(sizeof(int) == 4, \"requires a 32-bit int\");\n");
    let mut declarations = BTreeSet::new();
    for inst in &unit.code {
        if let Call(_, callee, args) = inst {
            declarations.insert((callee, args.len()));
        }
    }
    for (callee, count) in declarations {
        writeln!(out, "{};", prototype(callee, count)).unwrap();
    }
    writeln!(out, "{} {{", prototype(&unit.name, unit.params)).unwrap();
    // Each argument already has a slot. C's unspecified argument evaluation
    // order cannot reorder nested SPython calls.
    for inst in &unit.code {
        match inst {
            Arg(dst, i) => writeln!(out, "  int v{dst} = p{i};"),
            Const(dst, x) => writeln!(out, "  int v{dst} = {x};"),
            Binary(dst, op, a, b) => writeln!(out, "  int v{dst} = v{a} {} v{b};", op.symbol()),
            Call(dst, name, args) => {
                let args = args
                    .iter()
                    .map(|s| format!("v{s}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(out, "  int v{dst} = sp_{name}({args});")
            }
            Jz(slot, id) => writeln!(out, "  if (!v{slot}) goto b{id};"),
            Label(id) => writeln!(out, "b{id}: ;"),
            Ret(slot) => writeln!(out, "  return v{slot};"),
        }
        .unwrap();
    }
    out.push_str("}\n");
    out
}

const REGS: [&str; 6] = ["edi", "esi", "edx", "ecx", "r8d", "r9d"];
fn mem(slot: usize) -> String {
    format!("DWORD PTR [rbp - {}]", 4 * (slot + 1))
}

pub fn asm(unit: &Unit) -> String {
    // System V requires a 16-byte aligned stack before a call. The saved
    // frame pointer balances the incoming return address.
    let size = (unit.slots * 4).next_multiple_of(16);
    let name = &unit.name;
    let mut out = format!(
        ".intel_syntax noprefix\n.text\n.global sp_{name}\nsp_{name}:\npush rbp\nmov rbp, rsp\nsub rsp, {size}\n"
    );
    for inst in &unit.code {
        match inst {
            Arg(dst, i) => writeln!(out, "mov {}, {}", mem(*dst), REGS[*i]),
            Const(dst, x) => writeln!(out, "mov {}, {x}", mem(*dst)),
            Binary(dst, op, a, b) => {
                writeln!(out, "mov eax, {}", mem(*a)).unwrap();
                let (instruction, condition) = match op {
                    Op::Add => ("add", None),
                    Op::Sub => ("sub", None),
                    Op::Mul => ("imul", None),
                    Op::Lt => ("cmp", Some("l")),
                    Op::Le => ("cmp", Some("le")),
                    Op::Gt => ("cmp", Some("g")),
                    Op::Ge => ("cmp", Some("ge")),
                    Op::Eq => ("cmp", Some("e")),
                    Op::Ne => ("cmp", Some("ne")),
                };
                writeln!(out, "{instruction} eax, {}", mem(*b)).unwrap();
                // SETcc writes AL only. Zero extension makes the complete slot boolean.
                if let Some(cc) = condition {
                    writeln!(out, "set{cc} al\nmovzx eax, al").unwrap();
                }
                writeln!(out, "mov {}, eax", mem(*dst))
            }
            Call(dst, name, args) => {
                for (reg, slot) in REGS.iter().zip(args) {
                    writeln!(out, "mov {reg}, {}", mem(*slot)).unwrap();
                }
                writeln!(out, "call sp_{name}\nmov {}, eax", mem(*dst))
            }
            Jz(slot, id) => writeln!(out, "cmp {}, 0\nje .Lb{id}", mem(*slot)),
            Label(id) => writeln!(out, ".Lb{id}:"),
            Ret(slot) => writeln!(out, "mov eax, {}\nleave\nret", mem(*slot)),
        }
        .unwrap();
    }
    out
}
