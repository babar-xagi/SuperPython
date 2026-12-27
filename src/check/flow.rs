//! Forward interval analysis over the same jumps and stores the backends emit.
//! A proof failure is a source error. There is no bounds-trap fallback.
use super::*;
use std::collections::BTreeMap;

type State = Vec<Range>;

impl Range {
    fn point(kind: Type, n: i128) -> Self {
        Self {
            kind,
            low: n,
            high: n,
        }
    }

    fn join(self, other: Self) -> Self {
        Self {
            kind: self.kind,
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    // At a loop header, push growing endpoints out to the type limits.
    // Uninitialized temporary slots may have different kinds on incoming
    // edges. A declaration always overwrites them before use.
    fn widen(self, next: Self) -> Self {
        let full = Self::full(self.kind);
        Self {
            kind: self.kind,
            low: if next.low < self.low {
                full.low
            } else {
                self.low
            },
            high: if next.high > self.high {
                // A guarded outer i32 counter is at most MAX - 1. Preserve
                // that threshold across nested loop widening. If a later
                // path can actually reach MAX, widen again to the full type.
                if self.kind == Type::I32 && next.high < full.high {
                    full.high - 1
                } else {
                    full.high
                }
            } else {
                self.high
            },
        }
    }

    fn constrain(self, op: Op, rhs: Self, truth: bool) -> Option<Self> {
        let endpoint = match (op, truth) {
            (Op::Lt | Op::Le, true) | (Op::Ge | Op::Gt, false) => rhs.high,
            (Op::Ge | Op::Gt, true) | (Op::Lt | Op::Le, false) => rhs.low,
            (Op::Eq, true) | (Op::Ne, false) => {
                let low = self.low.max(rhs.low);
                let high = self.high.min(rhs.high);
                return (low <= high).then_some(Self { low, high, ..self });
            }
            (Op::Ne, true) | (Op::Eq, false) if rhs.low != rhs.high => return Some(self),
            _ => rhs.low,
        };
        self.restrict(op, endpoint, truth)
    }
}

// Only an immediately preceding comparison can refine its operands. A bool
// saved earlier could describe a value that has since been reassigned.
fn branch(state: &mut State, prev: &Inst, test: Slot, truth: bool) -> Option<()> {
    let flag = i128::from(truth);
    if flag < state[test].low || flag > state[test].high {
        return None;
    }
    state[test] = Range::point(state[test].kind, flag);
    if let Inst::Binary(dst, op, a, b) = *prev
        && dst == test
        && !matches!(state[a].kind,Type::Number(n) if n.float())
    {
        let reverse = match op {
            Op::Lt => Op::Gt,
            Op::Le => Op::Ge,
            Op::Gt => Op::Lt,
            Op::Ge => Op::Le,
            _ => op,
        };
        let (x, y) = (state[a], state[b]);
        state[a] = x.constrain(op, y, truth)?;
        state[b] = y.constrain(reverse, x, truth)?;
    }
    Some(())
}

// The slice constructor establishes offset + length <= capacity for
// each concrete execution. Independent intervals can lose that correlation.
fn indices(
    unit: &Unit,
    state: &State,
    r: Region,
    i: Slot,
    at: Pos,
) -> Checked<std::ops::RangeInclusive<usize>> {
    let index = state[i];
    let length = state[r.len];
    // A range index is immutable inside its body. Its captured upper
    // bound may be the exact same immutable slot as this sequence length.
    if index.low < 0 || (index.high >= length.low && unit.loop_bounds.get(&i) != Some(&r.len)) {
        return Err(at.error(format!(
            "cannot prove index {index} in bounds for length {length}"
        )));
    }
    let offset = state[r.offset];
    let lo = offset.low + index.low;
    let hi = (offset.high + index.high).min(r.capacity as i128 - 1);
    if lo < 0 || lo > hi {
        return Err(at.error("cannot prove backing array bounds"));
    }
    Ok((r.base + lo as usize)..=(r.base + hi as usize))
}

fn slice(s: &mut State, dst: Region, parent: Region, lo: Slot, hi: Slot, at: Pos) -> Checked<()> {
    let (start, end, len) = (s[lo], s[hi], s[parent.len]);
    if start.low < 0
        || (lo != hi && start.high > end.low)
        || (hi != parent.len && end.high > len.low)
    {
        return Err(at.error(format!(
            "cannot prove slice bounds 0 <= {start} <= {end} <= {len}"
        )));
    }
    let base = s[parent.offset];
    s[dst.offset] = Range {
        kind: Type::I32,
        low: base.low + start.low,
        high: (base.high + start.high).min(parent.capacity as i128),
    };
    s[dst.len] = if lo == hi {
        Range::point(Type::I32, 0)
    } else {
        Range {
            kind: Type::I32,
            low: end.low - start.high,
            high: end.high - start.low,
        }
    };
    Ok(())
}

// Visit small loops precisely, without replicating code in the executable.
// After the precision window, reprocess a header only when its invariant
// grows. Nested loops share a visit budget per header across outer trips.
const PRECISE_TRIPS: usize = 128;
#[derive(Default)]
struct Header {
    visits: usize,
    invariant: Option<State>,
}
impl Header {
    fn revisit(&mut self, s: &mut State) -> bool {
        self.visits += 1;
        if self.visits <= PRECISE_TRIPS {
            return true;
        }
        let Some(old) = &mut self.invariant else {
            self.invariant = Some(s.clone());
            return true;
        };
        let mut changed = false;
        for (before, now) in old.iter_mut().zip(s) {
            let wider = before.widen(*now);
            changed |= wider != *before;
            *now = wider;
            *before = wider;
        }
        changed
    }
}

fn enqueue(queue: &mut BTreeMap<usize, State>, pc: usize, s: State) {
    if let Some(existing) = queue.get_mut(&pc) {
        for (a, b) in existing.iter_mut().zip(s) {
            *a = a.join(b);
        }
    } else {
        queue.insert(pc, s);
    }
}

pub(super) fn verify(
    unit: &Unit,
    positions: &[Pos],
    signatures: &HashMap<String, Signature>,
) -> Checked<()> {
    use Inst::*;
    let sig = &signatures[&unit.name];
    let mut labels = HashMap::new();
    for (pc, inst) in unit.code.iter().enumerate() {
        if let Label(id) = inst {
            labels.insert(*id, pc);
        }
    }
    let mut headers = HashMap::<usize, Header>::new();
    let mut queue = BTreeMap::from([(0, vec![Range::full(Type::I32); unit.slots])]);
    // Process in instruction order so both arms normally meet at the join
    // before its successor is checked. Only back edges require widening.
    while let Some((pc, mut s)) = queue.pop_first() {
        let at = positions[pc];
        match &unit.code[pc] {
            Number(d, bits) => {
                let n = unit.numbers[d];
                let ty = Type::Number(n);
                s[*d] = if n.float() {
                    Range::full(ty)
                } else {
                    Range::point(
                        ty,
                        if n.signed() {
                            (*bits as i64).into()
                        } else {
                            (*bits).into()
                        },
                    )
                };
            }
            Text(d, _) => s[*d] = Range::full(Type::Str),
            TextLen(d, _) => {
                s[*d] = Range {
                    kind: Type::I32,
                    low: 0,
                    high: i32::MAX.into(),
                }
            }
            StorageWords(d, ..) => s[*d] = Range::full(Type::I32),
            RegionStorage(d, _, _, _, _, kind) => {
                s[*d] = Range::full(*kind);
                if kind.tagged() {
                    s[*d + 1] = Range::full(Type::I32);
                }
            }
            HandleValid(d, _) | TextValid(d, _) => s[*d] = Range::full(Type::Bool),
            Aggregate(d, fields) => {
                s[*d] = Range::full(unit.data[d]);
                for i in 0..4 {
                    s[*d + i + 1] = fields.get(i).map_or(Range::point(Type::I32, 0), |v| Range {
                        kind: Type::I32,
                        ..s[*v]
                    });
                }
            }
            Project(d, base, i, ty) => {
                let fact = Range {
                    kind: *ty,
                    ..s[*base + 1 + i]
                };
                let full = Range::full(*ty);
                s[*d] = if fact.fits(full) { fact } else { full };
            }
            Update(base, i, v) => {
                s[*base + 1 + i] = Range {
                    kind: Type::I32,
                    ..s[*v]
                }
            }
            Arg(dst, i) => {
                if unit.data.contains_key(dst) {
                    s[*dst + 1..*dst + 5].fill(Range::full(Type::I32));
                }
                s[*dst] = sig.params[*i].1;
                if s[*dst].kind.memory() {
                    s[*dst + 2] = Range {
                        kind: Type::I32,
                        low: 0,
                        high: i32::MAX.into(),
                    };
                }
            }
            Life(_) | Release(_) | Retire(_) => {}
            Arena { cursor, .. } | Reset(_, cursor) => s[*cursor] = Range::point(Type::I32, 0),
            Allocator(d, limit) => {
                s[*d] = Range {
                    kind: Type::Allocator,
                    ..s[*limit]
                }
            }
            Describe(d, r) => {
                s[*d] = Range::full(unit.memory[d]);
                s[*d + 2] = s[r.len];
            }
            Allocate(d, _, count) | Bump { dst: d, count, .. } => {
                if let Bump { cursor, base, .. } = unit.code[pc] {
                    s[cursor] = Range {
                        kind: Type::I32,
                        low: 0,
                        high: s[base + 2].high,
                    };
                }
                s[*d] = Range::full(Type::Buffer);
                s[*d + 2] = Range {
                    kind: Type::I32,
                    low: s[*count].low.max(0),
                    high: s[*count].high.max(0),
                };
                s[*d + 3] = Range::full(Type::Bool);
            }
            Forget(r) => s[r.base..r.base + r.capacity].fill(Range::full(r.elem)),
            Pack(d, present, v) => {
                s[*d] = Range::point(unit.tagged[d], i128::from(*present));
                s[*d + 1] = Range {
                    kind: Type::I32,
                    ..s[*v]
                };
            }
            Payload(d, src, kind) => {
                // The active variant establishes the payload type. Only
                // preserve a tighter interval when it fits that domain.
                let value = Range {
                    kind: *kind,
                    ..s[*src + 1]
                };
                let full = Range::full(*kind);
                s[*d] = if value.fits(full) { value } else { full };
            }
            CheckedMath(d, op, a, b) => {
                s[*d] = Range::full(unit.tagged[d]);
                s[*d + 1] = Range::full(Type::I32);
                let (x, y) = (s[*a], s[*b]);
                if x.low == x.high && y.low == y.high {
                    let (x, y) = (x.low as i32, y.low as i32);
                    let value = match op {
                        Math::Add => x.checked_add(y),
                        Math::Sub => x.checked_sub(y),
                        Math::Mul => x.checked_mul(y),
                        Math::Div => x.checked_div(y),
                        Math::Rem => x.checked_rem(y),
                    };
                    s[*d] = Range::point(unit.tagged[d], i128::from(value.is_some()));
                    if let Some(n) = value {
                        s[*d + 1] = Range::point(Type::I32, n.into());
                    }
                }
            }
            Get(d, r, i) => {
                // Both backends guard the read. A definitely valid lookup
                // also retains the possible values of the selected cells.
                s[*d] = Range::full(unit.tagged[d]);
                s[*d + 1] = Range::full(Type::I32);
                if s[*i].high < 0 || s[*i].low >= s[r.len].high {
                    s[*d] = Range::point(unit.tagged[d], 0);
                } else if !r.indirect
                    && let Ok(cells) = indices(unit, &s, *r, *i, at)
                {
                    s[*d] = Range::point(unit.tagged[d], 1);
                    let values = s[cells].iter().copied().reduce(Range::join).unwrap();
                    s[*d + 1] = Range {
                        kind: Type::I32,
                        ..values
                    };
                }
            }
            Const(dst, x, kind) => s[*dst] = Range::point(*kind, (*x).into()),
            Copy(d, v) | Set(d, v) => {
                s[*d] = s[*v];
                if unit.data.contains_key(d) {
                    s.copy_within(*v + 1..*v + 5, *d + 1);
                }
                if unit.tagged.contains_key(d) {
                    s[*d + 1] = s[*v + 1];
                }
            }
            Binary(d, op, a, b) => s[*d] = s[*a].binary(*op, s[*b], at)?,
            Array(base, items) => {
                for (i, v) in items.iter().enumerate() {
                    s[*base + i] = s[*v];
                }
            }
            Slice(dst, parent, lo, hi) => slice(&mut s, *dst, *parent, *lo, *hi, at)?,
            Load(d, r, i) => {
                let cells = indices(unit, &s, *r, *i, at)?;
                s[*d] = if r.indirect {
                    Range::full(r.elem)
                } else {
                    s[cells]
                        .iter()
                        .copied()
                        .reduce(Range::join)
                        .expect("nonempty proven range")
                };
            }
            Store(r, i, v) => {
                let cells = indices(unit, &s, *r, *i, at)?;
                let value = s[*v];
                if r.indirect {
                    // Dynamic storage carries no per-cell range facts.
                } else if cells.start() == cells.end() {
                    s[*cells.start()] = value;
                } else {
                    // Every candidate cell could retain its old value.
                    for cell in &mut s[cells] {
                        *cell = cell.join(value);
                    }
                }
            }
            Call(d, name, args, sites) => {
                let callee = unit.native_calls.get(d).unwrap_or(&signatures[name]);
                for ((slot, pos), (param, expected)) in args.iter().zip(sites).zip(&callee.params) {
                    let actual = s[*slot];
                    if !actual.fits(*expected) {
                        return Err(
                            pos.error(format!("{name}.{param} requires {expected}, got {actual}"))
                        );
                    }
                }
                s[*d] = callee.result;
                if unit.data.contains_key(d) {
                    s[*d + 1..*d + 5].fill(Range::full(Type::I32));
                }
                if callee.result.kind.memory() {
                    s[*d + 2] = Range {
                        kind: Type::I32,
                        low: 0,
                        high: i32::MAX.into(),
                    };
                }
                if callee.result.kind.tagged() {
                    s[*d + 1] = Range::full(Type::I32);
                }
            }
            Ret(slot) => {
                let actual = s[*slot];
                if !actual.fits(sig.result) {
                    return Err(at.error(format!("return requires {}, got {actual}", sig.result)));
                }
                continue;
            }
            Jz(test, id) => {
                let prev = &unit.code[pc - 1];
                let mut no = s.clone();
                if branch(&mut no, prev, *test, false).is_some() {
                    enqueue(&mut queue, labels[id], no);
                }
                if branch(&mut s, prev, *test, true).is_none() {
                    continue;
                }
            }
            Jump(id) => {
                let dest = labels[id];
                if dest > pc || headers.entry(dest).or_default().revisit(&mut s) {
                    enqueue(&mut queue, dest, s);
                }
                continue;
            }
            Label(_) => {}
        }
        enqueue(&mut queue, pc + 1, s);
    }
    Ok(())
}
