//! Extra scalars travel as bits in integer argument registers. SSE and
//! C11 operate at the declared float precision with contraction disabled.
use super::*;
use crate::numeric::Number;

pub(super) fn c(
    out: &mut String,
    n: Number,
    d: Slot,
    op: Op,
    a: Slot,
    b: Slot,
) -> std::fmt::Result {
    let cmp = op.precedence() == 1;
    let sign = op.symbol();
    if n.float() {
        let ty = if n == Number::F32 {
            "spy_f32"
        } else {
            "spy_f64"
        };
        for (i, slot) in [a, b].into_iter().enumerate() {
            writeln!(out, "  {ty} arg{d}_{i} = {{ .bits = v{slot} }};")?;
        }
        if cmp {
            writeln!(out, "  int v{d} = arg{d}_0.value {sign} arg{d}_1.value;")
        } else {
            writeln!(
                out,
                "  {ty} result{d} = {{ .value = arg{d}_0.value {sign} arg{d}_1.value }};"
            )?;
            writeln!(out, "  unsigned long long v{d} = result{d}.bits;")
        }
    } else if cmp {
        // Bias the sign bit so signed ordering works without implementation-
        // defined casts from unsigned values above LLONG_MAX.
        let bias = if n.signed() { " ^ (1ULL << 63)" } else { "" };
        writeln!(out, "  int v{d} = (v{a}{bias}) {sign} (v{b}{bias});")
    } else {
        writeln!(out, "  unsigned long long v{d} = v{a} {sign} v{b};")
    }
}

pub(super) fn asm(
    out: &mut String,
    n: Number,
    d: Slot,
    op: Op,
    a: Slot,
    b: Slot,
) -> std::fmt::Result {
    let cmp = op.precedence() == 1;
    if n.float() {
        let suffix = if n == Number::F32 { "ss" } else { "sd" };
        writeln!(out, "movq xmm0, {}\nmovq xmm1, {}", pair(a), pair(b))?;
        if !cmp {
            let instruction = match op {
                Op::Add => "add",
                Op::Sub => "sub",
                Op::Mul => "mul",
                Op::Div => "div",
                _ => unreachable!(),
            };
            writeln!(out, "{instruction}{suffix} xmm0, xmm1")?;
            if n == Number::F32 {
                writeln!(out, "movd eax, xmm0")?;
            } else {
                writeln!(out, "movq rax, xmm0")?;
            }
        } else {
            writeln!(out, "ucomi{suffix} xmm0, xmm1")?;
        }
    } else {
        let instruction = match op {
            Op::Add => "add",
            Op::Sub => "sub",
            Op::Mul => "imul",
            _ => "cmp",
        };
        writeln!(out, "mov rax, {}\n{instruction} rax, {}", pair(a), pair(b))?;
    }
    if !cmp {
        return writeln!(out, "mov {}, rax", pair(d));
    }
    let cc = match op {
        Op::Eq => "e",
        Op::Ne => "ne",
        Op::Lt => {
            if n.signed() {
                "l"
            } else {
                "b"
            }
        }
        Op::Le => {
            if n.signed() {
                "le"
            } else {
                "be"
            }
        }
        Op::Gt => {
            if n.signed() {
                "g"
            } else {
                "a"
            }
        }
        Op::Ge => {
            if n.signed() {
                "ge"
            } else {
                "ae"
            }
        }
        _ => unreachable!(),
    };
    writeln!(out, "set{cc} al")?;
    if n.float() {
        // UCOMIS sets PF on unordered operands. Only != accepts NaNs.
        if op == Op::Ne {
            writeln!(out, "setp cl\nor al, cl")?;
        } else {
            writeln!(out, "setnp cl\nand al, cl")?;
        }
    }
    writeln!(out, "movzx eax, al\nmov {}, eax", mem(d))
}
