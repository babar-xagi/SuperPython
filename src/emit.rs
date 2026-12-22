//! Render one checked unit at a time. Presentation and build paths share emitters.
use crate::check::{Inst::*, Region, Slot, Unit};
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
                Const(dst, x, _) => json!(["const", dst, x]),
                Binary(dst, op, a, b) => json!([op.symbol(), dst, a, b]),
                Call(dst, name, args, _) => {
                    let mut row = vec![json!("call"), json!(dst), json!(name)];
                    row.extend(args.iter().map(|s| json!(s)));
                    Value::Array(row)
                }
                Copy(d, v) => json!(["copy", d, v]),
                Set(d, v) => json!(["set", d, v]),
                Jump(id) => json!(["jump", id]),
                Array(base, items) => json!(["array", base, items]),
                Slice(r, p, a, b) => {
                    json!(["slice", r.base, r.offset, r.len, p.offset, p.len, a, b])
                }
                Load(d, r, i) => json!(["load", d, r.base, r.offset, r.len, i]),
                Store(r, i, v) => json!(["store", r.base, r.offset, r.len, i, v]),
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
        if let Call(_, callee, args, _) = inst {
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
            Const(dst, x, _) => writeln!(out, "  int v{dst} = {x};"),
            Binary(dst, op, a, b) => writeln!(out, "  int v{dst} = v{a} {} v{b};", op.symbol()),
            Call(dst, name, args, _) => {
                let args = args
                    .iter()
                    .map(|s| format!("v{s}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(out, "  int v{dst} = sp_{name}({args});")
            }
            Copy(d, v) => writeln!(out, "  int v{d} = v{v};"),
            Set(d, v) => writeln!(out, "  v{d} = v{v};"),
            Jump(id) => writeln!(out, "  goto b{id};"),
            Array(base, items) => {
                // C11 requires positive extents. No legal access can reach
                // the placeholder reserved for an empty array.
                writeln!(out, "  int a{base}[{}];", items.len().max(1)).unwrap();
                for (i, v) in items.iter().enumerate() {
                    writeln!(out, "  a{base}[{i}] = v{v};").unwrap();
                }
                Ok(())
            }
            Slice(r, p, a, b) => writeln!(
                out,
                "  int v{} = v{} + v{a};\n  int v{} = v{b} - v{a};",
                r.offset, p.offset, r.len
            ),
            Load(d, r, i) => writeln!(out, "  int v{d} = a{}[v{} + v{i}];", r.base, r.offset),
            Store(r, i, v) => writeln!(out, "  a{}[v{} + v{i}] = v{v};", r.base, r.offset),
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

// Frame slots grow downwards. The proven nonnegative index is
// zero-extended by the ecx write, then negated in 64 bits.
fn indexed(out: &mut String, r: &Region, i: Slot) -> String {
    writeln!(
        out,
        "mov ecx, {}\nadd ecx, {}\nneg rcx",
        mem(r.offset),
        mem(i)
    )
    .unwrap();
    format!("DWORD PTR [rbp + rcx*4 - {}]", 4 * (r.base + 1))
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
            Const(dst, x, _) => writeln!(out, "mov {}, {x}", mem(*dst)),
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
            Call(dst, name, args, _) => {
                for (reg, slot) in REGS.iter().zip(args) {
                    writeln!(out, "mov {reg}, {}", mem(*slot)).unwrap();
                }
                writeln!(out, "call sp_{name}\nmov {}, eax", mem(*dst))
            }
            Copy(d, v) | Set(d, v) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v), mem(*d)),
            Jump(id) => writeln!(out, "jmp .Lb{id}"),
            Array(base, items) => {
                for (i, v) in items.iter().enumerate() {
                    writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v), mem(*base + i)).unwrap();
                }
                Ok(())
            }
            Slice(r, p, a, b) => writeln!(
                out,
                "mov eax, {}\nadd eax, {}\nmov {}, eax\nmov eax, {}\nsub eax, {}\nmov {}, eax",
                mem(p.offset),
                mem(*a),
                mem(r.offset),
                mem(*b),
                mem(*a),
                mem(r.len)
            ),
            Load(d, r, i) => {
                let cell = indexed(&mut out, r, *i);
                writeln!(out, "mov eax, {cell}\nmov {}, eax", mem(*d))
            }
            Store(r, i, v) => {
                let cell = indexed(&mut out, r, *i);
                writeln!(out, "mov eax, {}\nmov {cell}, eax", mem(*v))
            }
            Jz(slot, id) => writeln!(out, "cmp {}, 0\nje .Lb{id}", mem(*slot)),
            Label(id) => writeln!(out, ".Lb{id}:"),
            Ret(slot) => writeln!(out, "mov eax, {}\nleave\nret", mem(*slot)),
        }
        .unwrap();
    }
    out
}
