//! Check all function bodies against their declared contracts, then expose scalar IR.
use crate::syntax::*;
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Clone, Copy, Debug)]
struct Range {
    kind: Type,
    low: i64,
    high: i64,
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.kind {
            Type::I32 => "i32",
            Type::Bool => "bool",
        };
        write!(f, "{name}[{}, {}]", self.low, self.high)
    }
}

impl Range {
    fn full(kind: Type) -> Self {
        let (low, high) = match kind {
            Type::I32 => (i32::MIN as i64, i32::MAX as i64),
            Type::Bool => (0, 1),
        };
        Self { kind, low, high }
    }

    fn fits(self, other: Self) -> bool {
        self.kind == other.kind && self.low >= other.low && self.high <= other.high
    }

    fn restrict(mut self, op: Op, value: i32, truth: bool) -> Option<Self> {
        let x = i64::from(value);
        match (op, truth) {
            (Op::Lt, true) | (Op::Ge, false) => self.high = self.high.min(x - 1),
            (Op::Le, true) | (Op::Gt, false) => self.high = self.high.min(x),
            (Op::Gt, true) | (Op::Le, false) => self.low = self.low.max(x + 1),
            (Op::Ge, true) | (Op::Lt, false) => self.low = self.low.max(x),
            (Op::Eq, true) | (Op::Ne, false) => {
                self.low = self.low.max(x);
                self.high = self.high.min(x)
            }
            (Op::Ne, true) | (Op::Eq, false) => {
                // One interval cannot encode a hole. Tighten endpoints only.
                if self.low == x {
                    self.low += 1
                }
                if self.high == x {
                    self.high -= 1
                }
            }
            _ => unreachable!("only comparisons refine bounds"),
        }
        (self.low <= self.high).then_some(self)
    }

    fn binary(self, op: Op, rhs: Self, at: Pos) -> Checked<Self> {
        if self.kind != Type::I32 || rhs.kind != Type::I32 {
            let operation = if op.precedence() == 1 {
                "comparison"
            } else {
                "arithmetic"
            };
            return Err(at.error(format!("{operation} expects i32 operands")));
        }
        // Every accepted operand fits i32. Its product with any other i32
        // fits i64, so the checker never wraps before detecting overflow.
        let (a, b, c, d) = (self.low, self.high, rhs.low, rhs.high);
        let (low, high) = match op {
            Op::Add => (a + c, b + d),
            Op::Sub => (a - d, b - c),
            Op::Mul => {
                let corners = [a * c, a * d, b * c, b * d];
                (
                    *corners.iter().min().unwrap(),
                    *corners.iter().max().unwrap(),
                )
            }
            _ => return Ok(Self::full(Type::Bool)),
        };
        let result = Self {
            kind: Type::I32,
            low,
            high,
        };
        if !result.fits(Self::full(Type::I32)) {
            return Err(at.error(format!(
                "cannot prove overflow safety for {}: {result}",
                op.symbol()
            )));
        }
        Ok(result)
    }
}

struct Signature {
    params: Vec<(String, Range)>,
    result: Range,
}
impl Signature {
    fn collect(f: &Function) -> Checked<Self> {
        let mut params: Vec<_> = f
            .params
            .iter()
            .map(|(n, t)| (n.clone(), Range::full(*t)))
            .collect();
        let mut result = Range::full(f.result);
        for contract in &f.contracts {
            let at = contract.at;
            let (name, op, value) = contract
                .condition
                .bound()
                .ok_or_else(|| at.error("contract must compare an i32 name with an i32 literal"))?;
            if op == Op::Ne {
                return Err(at.error("use a contiguous range for a contract"));
            }
            let subject = if contract.post {
                if name != "result" {
                    return Err(at.error("ensures must restrict result"));
                }
                &mut result
            } else {
                &mut params
                    .iter_mut()
                    .find(|(param, _)| param == name)
                    .ok_or_else(|| at.error("requires must restrict a parameter"))?
                    .1
            };
            if subject.kind != Type::I32 {
                return Err(at.error("range contracts require i32"));
            }
            *subject = subject
                .restrict(op, value, true)
                .ok_or_else(|| at.error("contradictory contract"))?;
        }
        Ok(Self { params, result })
    }
}

pub type Slot = usize;
#[derive(Debug)]
pub enum Inst {
    Arg(Slot, usize),
    Const(Slot, i32),
    Binary(Slot, Op, Slot, Slot),
    Call(Slot, String, Vec<Slot>),
    Jz(Slot, usize),
    Label(usize),
    Ret(Slot),
}

pub struct Unit {
    pub name: String,
    pub params: usize,
    pub slots: usize,
    pub code: Vec<Inst>,
}

#[derive(Clone, Copy)]
struct Value {
    slot: Slot,
    range: Range,
}
type Env = HashMap<String, Value>;
struct Lower<'a> {
    signatures: &'a HashMap<String, Signature>,
    unit: Unit,
    labels: usize,
}

impl Lower<'_> {
    fn emit(&mut self, range: Range, instruction: impl FnOnce(Slot) -> Inst) -> Value {
        let slot = self.unit.slots;
        self.unit.slots += 1;
        self.unit.code.push(instruction(slot));
        Value { slot, range }
    }

    fn expr(&mut self, e: &Expr, env: &Env) -> Checked<Value> {
        let at = e.at;
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) => {
                let (kind, x) = match e.kind {
                    ExprKind::Int(n) => (Type::I32, n),
                    ExprKind::Bool(b) => (Type::Bool, i32::from(b)),
                    _ => unreachable!(),
                };
                Ok(self.emit(
                    Range {
                        kind,
                        low: x.into(),
                        high: x.into(),
                    },
                    |dst| Inst::Const(dst, x),
                ))
            }
            ExprKind::Name(n) => env
                .get(n)
                .copied()
                .ok_or_else(|| at.error(format!("unknown local {n}"))),
            ExprKind::Binary(op, left, right) => {
                let a = self.expr(left, env)?;
                let b = self.expr(right, env)?;
                let range = a.range.binary(*op, b.range, at)?;
                Ok(self.emit(range, |dst| Inst::Binary(dst, *op, a.slot, b.slot)))
            }
            ExprKind::Call(name, args) => {
                let sig = self
                    .signatures
                    .get(name)
                    .filter(|_| !env.contains_key(name))
                    .ok_or_else(|| at.error(format!("unknown function {name}")))?;
                if sig.params.len() != args.len() {
                    return Err(at.error("incorrect arguments"));
                }
                let mut slots = Vec::new();
                for (arg, (param, expected)) in args.iter().zip(&sig.params) {
                    let value = self.expr(arg, env)?;
                    if !value.range.fits(*expected) {
                        return Err(arg.at.error(format!(
                            "{name}.{param} requires {expected}, got {}",
                            value.range
                        )));
                    }
                    slots.push(value.slot);
                }
                Ok(self.emit(sig.result, |dst| Inst::Call(dst, name.clone(), slots)))
            }
        }
    }

    fn block(&mut self, b: &Block, mut env: Env, result: Range) -> Checked<()> {
        for binding in &b.bindings {
            if env.contains_key(&binding.name) {
                return Err(binding.at.error("local is immutable"));
            }
            let value = self.expr(&binding.value, &env)?;
            if value.range.kind != binding.ty {
                return Err(binding
                    .at
                    .error(format!("incorrect local type: {}", value.range)));
            }
            env.insert(binding.name.clone(), value);
        }
        match &b.exit {
            Exit::Return(at, expr) => {
                let value = self.expr(expr, &env)?;
                if !value.range.fits(result) {
                    return Err(at.error(format!("return requires {result}, got {}", value.range)));
                }
                self.unit.code.push(Inst::Ret(value.slot));
            }
            Exit::Branch(condition, yes, no) => {
                let value = self.expr(condition, &env)?;
                if value.range.kind != Type::Bool {
                    return Err(condition.at.error("condition must be bool"));
                }
                self.labels += 1;
                let label = self.labels;
                self.unit.code.push(Inst::Jz(value.slot, label));
                // Each branch terminates. Its locals and narrowed ranges never
                // escape into the alternative, so no merge instruction is needed.
                for (truth, block) in [(true, yes), (false, no)] {
                    if !truth {
                        self.unit.code.push(Inst::Label(label))
                    }
                    let mut local = env.clone();
                    if let Some((name, op, x)) = condition.bound() {
                        let entry = local.get_mut(name).expect("checked comparison operand");
                        entry.range = entry
                            .range
                            .restrict(op, x, truth)
                            .ok_or_else(|| condition.at.error("unreachable branch"))?;
                    }
                    self.block(block, local, result)?;
                }
            }
        }
        Ok(())
    }
}

pub fn analyze(functions: &[Function]) -> Checked<Vec<Unit>> {
    let mut signatures = HashMap::new();
    for f in functions {
        if signatures
            .insert(f.name.clone(), Signature::collect(f)?)
            .is_some()
        {
            return Err(f.at.error("duplicate function"));
        }
    }
    if !signatures
        .get("main")
        .is_some_and(|s| s.params.is_empty() && s.result.kind == Type::I32)
    {
        return Err(Pos { line: 1, column: 1 }.error("expected def main() -> i32"));
    }
    let mut units = Vec::new();
    for f in functions {
        let sig = &signatures[&f.name];
        let mut lower = Lower {
            signatures: &signatures,
            labels: 0,
            unit: Unit {
                name: f.name.clone(),
                params: sig.params.len(),
                slots: 0,
                code: Vec::new(),
            },
        };
        let mut env = Env::new();
        for (i, (name, range)) in sig.params.iter().enumerate() {
            env.insert(name.clone(), lower.emit(*range, |dst| Inst::Arg(dst, i)));
        }
        lower.block(&f.body, env, sig.result)?;
        units.push(lower.unit);
    }
    reject_cycles(functions, &units)?;
    Ok(units)
}

// Iterative DFS keeps long forward-call chains off the compiler's call stack.
fn reject_cycles(functions: &[Function], units: &[Unit]) -> Checked<()> {
    let ids: HashMap<_, _> = units
        .iter()
        .enumerate()
        .map(|(i, u)| (&u.name, i))
        .collect();
    let mut active = HashSet::new();
    let mut done = HashSet::new();
    for start in 0..units.len() {
        let mut work = vec![(start, false)];
        while let Some((index, leaving)) = work.pop() {
            if leaving {
                active.remove(&index);
                done.insert(index);
            } else if !done.contains(&index) {
                if !active.insert(index) {
                    return Err(functions[index]
                        .at
                        .error("recursive call cycle unsupported"));
                }
                work.push((index, true));
                for inst in units[index].code.iter().rev() {
                    if let Inst::Call(_, callee, _) = inst {
                        work.push((ids[callee], false))
                    }
                }
            }
        }
    }
    Ok(())
}
