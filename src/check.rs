//! Check all function bodies against their declared contracts, then expose verified IR.
pub mod effects;
mod flow;
mod handling;
mod incremental;
pub use incremental::Incremental;
mod lower;
mod ownership;
use crate::syntax::*;
pub(crate) use ownership::Event;
use ownership::Place;
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
struct Range {
    kind: Type,
    low: i128,
    high: i128,
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.kind {
            Type::I32 => "i32",
            Type::Bool => "bool",
            Type::Str => return f.write_str("str"),
            Type::Handle(k) => return write!(f, "{k}"),
            Type::Number(n) => {
                let name = format!("{n:?}").to_lowercase();
                if n.float() {
                    return f.write_str(&name);
                }
                return write!(f, "{name}[{}, {}]", self.low, self.high);
            }
            t => return write!(f, "{t:?}"),
        };
        write!(f, "{name}[{}, {}]", self.low, self.high)
    }
}

impl Range {
    fn full(kind: Type) -> Self {
        let (low, high) = match kind {
            Type::I32 => (i32::MIN as i128, i32::MAX as i128),
            Type::Bool | Type::Option(_) | Type::Result(..) => (0, 1),
            Type::Fault(_) => (1, 5),
            Type::Number(n) => n.limits(),
            Type::Handle(_) | Type::Str => (0, 0),
            Type::Data(_) | Type::Unit | Type::View(..) | Type::Buffer => (0, 0),
            Type::Allocator => (i32::MIN as i128, i32::MAX as i128),
        };
        Self { kind, low, high }
    }

    fn fits(self, other: Self) -> bool {
        self.kind == other.kind && self.low >= other.low && self.high <= other.high
    }

    fn restrict(mut self, op: Op, x: i128, truth: bool) -> Option<Self> {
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
        if !op.accepts(self.kind, rhs.kind) {
            let operation = if op.precedence() == 1 {
                "comparison"
            } else {
                "arithmetic"
            };
            return Err(at.error(format!("{operation} expects i32 operands")));
        }
        if matches!(self.kind,Type::Number(n) if n.float()) {
            return Ok(Self::full(if op.precedence() == 1 {
                Type::Bool
            } else {
                self.kind
            }));
        }
        // A u64 product may exceed i128. Saturation here is strictly
        // outside every source domain, so the proof below must reject it.
        let (a, b, c, d) = (self.low, self.high, rhs.low, rhs.high);
        let (low, high) = match op {
            Op::Add => (a + c, b + d),
            Op::Sub => (a - d, b - c),
            Op::Mul => {
                let corners = [
                    a.saturating_mul(c),
                    a.saturating_mul(d),
                    b.saturating_mul(c),
                    b.saturating_mul(d),
                ];
                (
                    *corners.iter().min().unwrap(),
                    *corners.iter().max().unwrap(),
                )
            }
            _ => return Ok(Self::full(Type::Bool)),
        };
        let result = Self {
            kind: self.kind,
            low,
            high,
        };
        if !result.fits(Self::full(self.kind)) {
            return Err(at.error(format!(
                "cannot prove overflow safety for {}: {result}",
                op.symbol()
            )));
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, serde::Serialize)]
struct Signature {
    failure: Option<Atom>,
    origins: Vec<usize>,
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
                .restrict(op, value.into(), true)
                .ok_or_else(|| at.error("contradictory contract"))?;
        }
        let mut origins = Vec::new();
        match (f.result, &f.borrows) {
            (Type::View(elem, false), Some(names)) => {
                for name in names {
                    let idx = f
                        .params
                        .iter()
                        .position(|(n, t)| n == name && matches!(t,Type::View(a,_) if *a==elem))
                        .ok_or_else(|| f.at.error(format!("invalid borrow origin {name}")))?;
                    origins.push(idx);
                }
            }
            (Type::View(_, false), None) => {
                origins.extend(
                    f.params
                        .iter()
                        .enumerate()
                        .filter_map(|(i, (_, t))| matches!(t, Type::View(..)).then_some(i)),
                );
                if origins.len() > 1 {
                    return Err(f.at.error(
                        "a shared view needs one inferred origin or explicit borrows(...)",
                    ));
                }
            }
            (_, Some(_)) => return Err(f.at.error("borrows requires a shared view return")),
            _ => {}
        }
        Ok(Self {
            failure: f.failure,
            params,
            result,
            origins,
        })
    }
}

pub type Slot = usize;
/// Offsets and lengths are immutable scalar slots. Capacity is the size of
/// the original backing array, even for a slice of another slice.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Region {
    pub indirect: bool,
    pub elem: Type,
    pub base: Slot,
    pub capacity: usize,
    pub offset: Slot,
    pub len: Slot,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub enum Inst {
    Number(Slot, u64),
    Text(Slot, String),
    TextLen(Slot, Slot),
    TextValid(Slot, Slot),
    HandleValid(Slot, Slot),
    StorageWords(Slot, i32, Slot, Option<Slot>),
    // Destination, layout, logical capacity, checked bump, old owner, result.
    RegionStorage(Slot, i32, Slot, Slot, Option<Slot>, Type),
    Aggregate(Slot, Vec<Slot>),
    Project(Slot, Slot, usize, Type),
    Update(Slot, usize, Slot),
    Arena {
        borrowed: bool,
        id: usize,
        base: Slot,
        cursor: Slot,
        policy: Option<String>,
    },
    Bump {
        dst: Slot,
        base: Slot,
        cursor: Slot,
        start: Slot,
        count: Slot,
    },
    Reset(usize, Slot),
    Retire(Slot),
    Life(Event),
    Describe(Slot, Region),
    Allocator(Slot, Slot),
    Allocate(Slot, Slot, Slot),
    Release(Slot),
    Forget(Region),
    Arg(Slot, usize),
    Pack(Slot, bool, Slot),
    Payload(Slot, Slot, Type),
    CheckedMath(Slot, Math, Slot, Slot),
    Get(Slot, Region, Slot),
    Const(Slot, i32, Type),
    Copy(Slot, Slot),
    Set(Slot, Slot),
    Array(Slot, Vec<Slot>),
    Slice(Region, Region, Slot, Slot),
    Load(Slot, Region, Slot),
    Store(Region, Slot, Slot),
    Jump(usize),
    Binary(Slot, Op, Slot, Slot),
    Call(Slot, String, Vec<Slot>, Vec<Pos>),
    Jz(Slot, usize),
    Label(usize),
    Ret(Slot),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Unit {
    #[serde(skip)] // Only needed during local flow verification.
    native_calls: HashMap<Slot, Signature>,
    pub handles: HashSet<Slot>,
    pub numbers: HashMap<Slot, crate::numeric::Number>,
    pub origins: Vec<String>,
    pub data: HashMap<Slot, Type>,
    pub regions: HashMap<Slot, usize>,
    pub positions: Vec<Pos>,
    pub cleanup_sites: HashSet<usize>,
    pub at: Pos,
    pub public: bool,
    pub declared: Option<Effects>,
    pub observed: Effects,
    pub required: Effects,
    pub memory: HashMap<Slot, Type>,
    pub places: Vec<Place>,
    pub loop_bounds: HashMap<Slot, Slot>,
    pub name: String,
    pub params: Vec<Type>,
    pub result: Type,
    /// Tagged values reserve adjacent discriminator and payload slots.
    pub tagged: HashMap<Slot, Type>,
    pub slots: usize,
    pub code: Vec<Inst>,
}

impl Unit {
    /// True marks a placement policy reference. A real policy call is
    /// recorded separately when a bump is lowered.
    pub fn dependencies(&self) -> impl Iterator<Item = (&str, bool)> {
        self.code.iter().filter_map(|inst| match inst {
            Inst::Call(_, name, ..) => Some((name.as_str(), false)),
            Inst::Arena {
                policy: Some(name), ..
            } => Some((name.as_str(), true)),
            _ => None,
        })
    }
}

pub fn analyze(
    functions: &[Function],
    catalog: &Catalog,
    incremental: &mut Incremental,
) -> Checked<Vec<Unit>> {
    let mut signatures = HashMap::new();
    for f in crate::library::FUNCTIONS {
        signatures.insert(
            f.symbol(),
            Signature {
                failure: None,
                origins: vec![],
                params: f
                    .params
                    .iter()
                    .enumerate()
                    .map(|(i, t)| (format!("arg{}", i + 1), Range::full(*t)))
                    .collect(),
                result: Range::full(f.result),
            },
        );
    }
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
        return Err(Pos {
            file: 0,
            line: 1,
            column: 1,
        }
        .error("expected def main() -> i32"));
    }
    incremental.prepare(functions, catalog, &signatures);
    let mut units = Vec::new();
    let mut pending = std::collections::VecDeque::new();
    let mut candidates = HashMap::new();
    for f in functions {
        if f.on_demand {
            candidates.insert(&f.name, f);
        } else {
            pending.push_back(f);
        }
    }
    // Discover transitively requested variants from checked calls. Removing
    // each entry once also bounds the worklist for cyclic programs.
    while let Some(f) = pending.pop_front() {
        if f.params.iter().map(|p| p.1.words()).sum::<usize>() > 6 {
            return Err(f.at.error("specialization exceeds six register words"));
        }
        let unit = if let Some(unit) = incremental.take(f) {
            unit
        } else {
            let (mut unit, positions) = lower::function(f, &signatures, catalog)?;
            ownership::verify(&unit, &positions)?;
            handling::verify(&unit, &positions)?;
            flow::verify(&unit, &positions, &signatures)?;
            unit.positions = positions;
            unit
        };
        for inst in &unit.code {
            if let Inst::Call(_, name, ..) = inst
                && let Some(next) = candidates.remove(name)
            {
                pending.push_back(next);
            }
        }
        units.push(unit);
    }
    let order = reject_cycles(&units)?;
    effects::verify(&mut units, order)?;
    Ok(units)
}

// Iterative DFS keeps long forward-call chains off the compiler's call stack.
fn reject_cycles(units: &[Unit]) -> Checked<Vec<usize>> {
    let mut order = Vec::new();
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
                order.push(index);
            } else if !done.contains(&index) {
                if !active.insert(index) {
                    return Err(units[index].at.error("recursive call cycle unsupported"));
                }
                work.push((index, true));
                for inst in units[index].code.iter().rev() {
                    if let Inst::Call(_, callee, _, _) = inst
                        && crate::library::lookup(callee).is_none()
                    {
                        work.push((ids[callee], false))
                    }
                }
            }
        }
    }
    Ok(order)
}
