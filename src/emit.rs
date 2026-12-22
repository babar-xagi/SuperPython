//! Render one checked unit at a time. Presentation and build paths share emitters.
use crate::check::{Inst::*, Region, Slot, Unit};
use crate::syntax::{Math, Op, Type};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fmt::Write;

pub fn ir(unit: &Unit) -> Value {
    Value::Array(
        unit.code
            .iter()
            .map(|inst| match inst {
                Pack(d, tag, v) => json!(["pack", d, tag, v]),
                Payload(d, v, _) => json!(["payload", d, v]),
                CheckedMath(d, op, a, b) => {
                    json!([format!("checked_{op:?}").to_lowercase(), d, a, b])
                }
                Get(d, r, i) => json!(["get", d, r.base, r.offset, r.len, i]),
                Jz(v, id) if unit.tagged.contains_key(v) => json!(["jz_tag", v, id]),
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

// In both ABIs bit 32 is the success/presence flag. The low 32 bits
// hold the payload, preserving every i32 value including INT_MIN.
fn c_type(tagged: bool) -> &'static str {
    if tagged { "unsigned long long" } else { "int" }
}

fn prototype(name: &str, tagged: bool, args: impl Iterator<Item = bool>) -> String {
    let mut args = args
        .enumerate()
        .map(|(i, t)| format!("{} p{i}", c_type(t)))
        .collect::<Vec<_>>()
        .join(", ");
    if args.is_empty() {
        args = "void".into();
    }
    format!("{} sp_{name}({args})", c_type(tagged))
}

fn math_c(out: &mut String, d: Slot, op: Math, a: Slot, b: Slot) -> std::fmt::Result {
    let symbol = match op {
        Math::Add => "+",
        Math::Sub => "-",
        Math::Mul => "*",
        Math::Div => "/",
        Math::Rem => "%",
    };
    let error = op.error().code().unwrap();
    if matches!(op, Math::Div | Math::Rem) {
        // C evaluates only the selected conditional arm. Reject both trap
        // cases before evaluating / or %, including INT_MIN % -1.
        writeln!(
            out,
            "  unsigned long long v{d} = v{b} == 0 || (v{a} == -2147483648LL && v{b} == -1) ? {error}ULL : (1ULL << 32) | (unsigned)(v{a} {symbol} v{b});"
        )
    } else {
        writeln!(out, "  long long wide{d} = (long long)v{a} {symbol} v{b};")?;
        writeln!(
            out,
            "  unsigned long long v{d} = wide{d} < -2147483648LL || wide{d} > 2147483647LL ? {error}ULL : (1ULL << 32) | (unsigned)wide{d};"
        )
    }
}

pub fn c11(unit: &Unit) -> String {
    let mut out = String::from("_Static_assert(sizeof(int) == 4, \"requires a 32-bit int\");\n");
    let wide = |v: &Slot| unit.tagged.contains_key(v);
    let mut declarations = BTreeSet::new();
    for inst in &unit.code {
        if let Call(d, callee, args, _) = inst {
            declarations.insert((callee, prototype(callee, wide(d), args.iter().map(wide))));
        }
    }
    for (_, decl) in declarations {
        writeln!(out, "{decl};").unwrap();
    }
    writeln!(
        out,
        "{} {{",
        prototype(
            &unit.name,
            unit.result.tagged(),
            unit.params.iter().copied().map(Type::tagged)
        )
    )
    .unwrap();
    // Each argument already has a slot. C's unspecified argument evaluation
    // order cannot reorder nested SPython calls.
    for inst in &unit.code {
        match inst {
            Arg(dst, i) => writeln!(out, "  {} v{dst} = p{i};", c_type(wide(dst))),
            Pack(d, tag, v) => writeln!(
                out, "  unsigned long long v{d} = ({}ULL << 32) | (unsigned)v{v};",
                u8::from(*tag)
            ),
            // Rebuild the signed word without an out-of-range unsigned-to-int cast.
            Payload(d, v, _) => writeln!(
                out, "  int v{d} = (int)(v{v} & 2147483647ULL) + ((v{v} & 2147483648ULL) ? (-2147483647 - 1) : 0);"
            ),
            Get(d, r, i) => writeln!(
                out, "  unsigned long long v{d} = v{i} >= 0 && v{i} < v{} ? (1ULL << 32) | (unsigned)a{}[v{} + v{i}] : 0ULL;",
                r.len, r.base, r.offset
            ),
            CheckedMath(d, op, a, b) => math_c(&mut out, *d, *op, *a, *b),
            Jz(v, id) if wide(v) => writeln!(out, "  if (!(v{v} >> 32)) goto b{id};"),
            Const(dst, x, _) => writeln!(out, "  int v{dst} = {x};"),
            Binary(dst, op, a, b) => writeln!(out, "  int v{dst} = v{a} {} v{b};", op.symbol()),
            Call(dst, name, args, _) => {
                let args = args
                    .iter()
                    .map(|s| format!("v{s}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(out, "  {} v{dst} = sp_{name}({args});", c_type(wide(dst)))
            }
            Copy(d, v) => writeln!(out, "  {} v{d} = v{v};", c_type(wide(d))),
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
const WIDE_REGS: [&str; 6] = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"];
fn pair(slot: Slot) -> String {
    format!("QWORD PTR [rbp - {}]", 4 * (slot + 2))
}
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

fn math_asm(out: &mut String, d: Slot, op: Math, a: Slot, b: Slot) -> std::fmt::Result {
    writeln!(out, "mov eax, {}\nmov ecx, {}", mem(a), mem(b))?;
    match op {
        Math::Add | Math::Sub | Math::Mul => {
            let opcode = match op {
                Math::Add => "add",
                Math::Sub => "sub",
                _ => "imul",
            };
            writeln!(out, "{opcode} eax, ecx\njo .Lerror{d}")?;
        }
        Math::Div | Math::Rem => {
            writeln!(
                out,
                "test ecx, ecx\njz .Lerror{d}\ncmp ecx, -1\njne .Ldivide{d}\ncmp eax, -2147483648\nje .Lerror{d}\n.Ldivide{d}:\ncdq\nidiv ecx"
            )?;
            if matches!(op, Math::Rem) {
                writeln!(out, "mov eax, edx")?;
            }
        }
    }
    writeln!(
        out,
        "mov {}, 1\nmov {}, eax\njmp .Ldone{d}",
        mem(d),
        mem(d + 1)
    )?;
    writeln!(
        out,
        ".Lerror{d}:\nmov {}, {}\n.Ldone{d}:",
        pair(d),
        op.error().code().unwrap()
    )
}

pub fn asm(unit: &Unit) -> String {
    let wide = |v: &Slot| unit.tagged.contains_key(v);
    // System V requires a 16-byte aligned stack before a call. The saved
    // frame pointer balances the incoming return address.
    let size = (unit.slots * 4).next_multiple_of(16);
    let name = &unit.name;
    let mut out = format!(
        ".intel_syntax noprefix\n.text\n.global sp_{name}\nsp_{name}:\npush rbp\nmov rbp, rsp\nsub rsp, {size}\n"
    );
    for inst in &unit.code {
        match inst {
            Arg(dst, i) if wide(dst) => writeln!(out, "mov {}, {}", pair(*dst), WIDE_REGS[*i]),
            Arg(dst, i) => writeln!(out, "mov {}, {}", mem(*dst), REGS[*i]),
            Pack(d, tag, v) => writeln!(
                out,
                "mov {}, {}\nmov eax, {}\nmov {}, eax",
                mem(*d),
                u8::from(*tag),
                mem(*v),
                mem(*d + 1)
            ),
            Payload(d, v, _) => writeln!(out, "mov eax, {}\nmov {}, eax", mem(*v + 1), mem(*d)),
            CheckedMath(d, op, a, b) => math_asm(&mut out, *d, *op, *a, *b),
            Get(d, r, i) => {
                // A single unsigned comparison also rejects negative indices.
                writeln!(
                    out,
                    "mov {}, 0\nmov eax, {}\ncmp eax, {}\njae .Lmiss{d}",
                    pair(*d),
                    mem(*i),
                    mem(r.len)
                )
                .unwrap();
                let cell = indexed(&mut out, r, *i);
                writeln!(
                    out,
                    "mov eax, {cell}\nmov {}, eax\nmov {}, 1\n.Lmiss{d}:",
                    mem(*d + 1),
                    mem(*d)
                )
            }
            Ret(v) if wide(v) => writeln!(out, "mov rax, {}\nleave\nret", pair(*v)),
            Copy(d, v) | Set(d, v) if wide(d) => {
                writeln!(out, "mov rax, {}\nmov {}, rax", pair(*v), pair(*d))
            }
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
                for (i, slot) in args.iter().enumerate() {
                    let (reg, src) = if wide(slot) {
                        (WIDE_REGS[i], pair(*slot))
                    } else {
                        (REGS[i], mem(*slot))
                    };
                    writeln!(out, "mov {reg}, {src}").unwrap();
                }
                let (dest, reg) = if wide(dst) {
                    (pair(*dst), "rax")
                } else {
                    (mem(*dst), "eax")
                };
                writeln!(out, "call sp_{name}\nmov {dest}, {reg}")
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
