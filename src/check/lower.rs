//! Lower well-typed statements once. The flow pass checks all reachable
//! executions of these instructions, including later trips around a loop.
use super::*;
mod tagged;

#[derive(Clone, Copy)]
struct Scalar {
    slot: Slot,
    // Type and declared bounds for diagnostics. Flow facts live in flow.rs.
    declared: Range,
    mutable: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Owned(bool),
    Shared,
    Exclusive,
}

#[derive(Clone, Copy)]
struct Sequence {
    region: Region,
    elem: Type,
    access: Access,
}

#[derive(Clone, Copy)]
enum Local {
    Scalar(Scalar),
    Sequence(Sequence),
}
type Env = HashMap<String, Local>;

#[derive(Clone, Copy)]
struct Loop {
    next: usize,
    done: usize,
}

struct Lower<'a> {
    signatures: &'a HashMap<String, Signature>,
    unit: Unit,
    positions: Vec<Pos>,
    labels: usize,
}

pub(super) fn function(
    f: &Function,
    signatures: &HashMap<String, Signature>,
) -> Checked<(Unit, Vec<Pos>)> {
    let sig = &signatures[&f.name];
    let mut lower = Lower {
        signatures,
        unit: Unit {
            name: f.name.clone(),
            params: f.params.iter().map(|(_, t)| *t).collect(),
            result: f.result,
            tagged: HashMap::new(),
            slots: 0,
            code: Vec::new(),
        },
        positions: Vec::new(),
        labels: 0,
    };
    let mut env = Env::new();
    for (i, (name, range)) in sig.params.iter().enumerate() {
        let arg = lower.emit(f.at, *range, |dst| Inst::Arg(dst, i));
        env.insert(name.clone(), Local::Scalar(arg));
    }
    if lower.block(&f.body, env, None)? {
        return Err(f.body.end.error("function must return on every path"));
    }
    Ok((lower.unit, lower.positions))
}

fn fresh(env: &Env, name: &str, at: Pos) -> Checked<()> {
    if env.contains_key(name) {
        return Err(at.error(format!("duplicate local {name}")));
    }
    Ok(())
}

// Loans end at the end of the declaring block. Any exclusive loan locks
// the entire owner, including when only a subrange is used.
fn sequence(env: &Env, name: &str, write: bool, at: Pos) -> Checked<Sequence> {
    let Some(Local::Sequence(seq)) = env.get(name) else {
        return Err(at.error(format!("expected array or slice: {name}")));
    };
    if write && matches!(seq.access, Access::Owned(false) | Access::Shared) {
        return Err(at.error("cannot write to immutable array or shared view"));
    }
    if matches!(seq.access, Access::Owned(_)) {
        for other in env.values() {
            if let Local::Sequence(loan) = other
                && loan.region.base == seq.region.base
                && (loan.access == Access::Exclusive || (write && loan.access == Access::Shared))
            {
                return Err(at.error(format!("{name} is already borrowed")));
            }
        }
    }
    Ok(*seq)
}

fn named(e: &Expr) -> Checked<&str> {
    if let ExprKind::Name(name) = &e.kind {
        Ok(name)
    } else {
        Err(e.at.error("expected a named array or slice"))
    }
}

impl Lower<'_> {
    fn push(&mut self, at: Pos, inst: Inst) {
        self.positions.push(at);
        self.unit.code.push(inst);
    }
    fn reserve(&mut self, n: usize) -> Slot {
        let start = self.unit.slots;
        self.unit.slots += n;
        start
    }
    fn label(&mut self) -> usize {
        self.labels += 1;
        self.labels
    }
    fn emit(&mut self, at: Pos, declared: Range, inst: impl FnOnce(Slot) -> Inst) -> Scalar {
        let slot = if declared.kind.tagged() {
            let slot = self.reserve(2);
            self.unit.tagged.insert(slot, declared.kind);
            slot
        } else {
            self.reserve(1)
        };
        self.push(at, inst(slot));
        Scalar {
            slot,
            declared,
            mutable: false,
        }
    }
    fn constant(&mut self, at: Pos, kind: Type, x: i32) -> Scalar {
        self.emit(
            at,
            Range {
                kind,
                low: x.into(),
                high: x.into(),
            },
            |d| Inst::Const(d, x, kind),
        )
    }
    fn integer(&mut self, e: &Expr, env: &Env) -> Checked<Slot> {
        let v = self.expr(e, env)?;
        if v.declared.kind != Type::I32 {
            return Err(e.at.error("expected i32 index or range bound"));
        }
        Ok(v.slot)
    }
    fn expr(&mut self, e: &Expr, env: &Env) -> Checked<Scalar> {
        self.expected(e, env, None)
    }
    fn expected(&mut self, e: &Expr, env: &Env, expected: Option<Type>) -> Checked<Scalar> {
        let at = e.at;
        match &e.kind {
            ExprKind::Try(inner) => self.propagate(at, inner, env),
            ExprKind::Call(name, args)
                if matches!(name.as_str(), "some" | "none" | "ok" | "err") =>
            {
                self.construct(at, name, args, env, expected)
            }
            ExprKind::Call(name, args) if name == "get" => self.get(at, args, env),
            ExprKind::Int(x) => Ok(self.constant(at, Type::I32, *x)),
            ExprKind::Bool(x) => Ok(self.constant(at, Type::Bool, i32::from(*x))),
            ExprKind::Name(name) => {
                if let Some(category) = Atom::named(name)
                    && let Some(code) = category.code()
                {
                    return Ok(self.constant(at, category.ty(), code));
                }
                match env.get(name) {
                    Some(Local::Scalar(v)) => Ok(*v),
                    Some(_) => Err(at.error("an array or slice cannot be used as a scalar")),
                    None => Err(at.error(format!("unknown local {name}"))),
                }
            }
            ExprKind::Binary(op, left, right) => {
                let a = self.expr(left, env)?;
                let b = self.expr(right, env)?;
                let cmp = op.precedence() == 1;
                if !op.accepts(a.declared.kind, b.declared.kind) {
                    return Err(at.error(if cmp {
                        "comparison expects i32 operands"
                    } else {
                        "arithmetic expects i32 operands"
                    }));
                }
                let ty = if cmp { Type::Bool } else { Type::I32 };
                Ok(self.emit(at, Range::full(ty), |d| {
                    Inst::Binary(d, *op, a.slot, b.slot)
                }))
            }
            ExprKind::Index(name, i) => {
                let seq = sequence(env, name, false, at)?;
                let index = self.integer(i, env)?;
                Ok(self.emit(i.at, Range::full(seq.elem), |d| {
                    Inst::Load(d, seq.region, index)
                }))
            }
            ExprKind::Call(name, args) if name == "len" => {
                let [arg] = args.as_slice() else {
                    return Err(at.error("len expects one argument"));
                };
                let seq = sequence(env, named(arg)?, false, at)?;
                Ok(Scalar {
                    slot: seq.region.len,
                    declared: Range::full(Type::I32),
                    mutable: false,
                })
            }
            ExprKind::Call(name, args) => {
                if let Some(op) = Math::named(name) {
                    return self.checked_math(at, op, args, env);
                }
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
                    let v = self.expected(arg, env, Some(expected.kind))?;
                    if v.declared.kind != expected.kind {
                        return Err(arg.at.error(format!(
                            "{name}.{param} requires {expected}, got {}",
                            v.declared
                        )));
                    }
                    slots.push(v.slot);
                }
                Ok(self.emit(at, sig.result, |d| {
                    Inst::Call(d, name.clone(), slots, args.iter().map(|e| e.at).collect())
                }))
            }
            _ => Err(at.error("array or slice requires a local binding")),
        }
    }

    fn array(
        &mut self,
        items: &[Expr],
        ty: Option<Annotation>,
        mutable: bool,
        env: &Env,
        at: Pos,
    ) -> Checked<Sequence> {
        let mut elem = match ty {
            Some(Annotation::Array(t, n)) if n == items.len() => Some(t),
            Some(_) => return Err(at.error("incorrect array type or length")),
            None => None,
        };
        let mut slots = Vec::new();
        for item in items {
            let v = self.expr(item, env)?;
            if v.declared.kind.primitive().is_none() {
                return Err(item.at.error("array elements must be i32 or bool"));
            }
            if *elem.get_or_insert(v.declared.kind) != v.declared.kind {
                return Err(item.at.error("incorrect array element type"));
            }
            slots.push(v.slot);
        }
        let elem = elem.ok_or_else(|| at.error("empty array needs an Array[T, 0] annotation"))?;
        let capacity = slots.len();
        let n = i32::try_from(capacity).map_err(|_| at.error("array length outside i32"))?;
        // Reserve a distinct identity even for an empty array.
        let base = self.reserve(capacity.max(1));
        self.push(at, Inst::Array(base, slots));
        let offset = self.constant(at, Type::I32, 0).slot;
        let len = self.constant(at, Type::I32, n).slot;
        Ok(Sequence {
            region: Region {
                base,
                capacity,
                offset,
                len,
            },
            elem,
            access: Access::Owned(mutable),
        })
    }

    fn borrow(
        &mut self,
        source: &str,
        exclusive: bool,
        bounds: Option<(&Expr, &Expr)>,
        env: &Env,
        at: Pos,
    ) -> Checked<Sequence> {
        let mut seq = sequence(env, source, exclusive, at)?;
        if seq.access == Access::Exclusive {
            return Err(at.error("reborrowing an exclusive slice is unsupported"));
        }
        if let Some((start, end)) = bounds {
            let lo = self.integer(start, env)?;
            let hi = self.integer(end, env)?;
            let parent = seq.region;
            seq.region.offset = self.reserve(1);
            seq.region.len = self.reserve(1);
            self.push(at, Inst::Slice(seq.region, parent, lo, hi));
        }
        seq.access = if exclusive {
            Access::Exclusive
        } else {
            Access::Shared
        };
        Ok(seq)
    }

    fn bind(
        &mut self,
        env: &Env,
        mutable: bool,
        ty: Option<Annotation>,
        e: &Expr,
        at: Pos,
    ) -> Checked<Local> {
        let seq = match &e.kind {
            ExprKind::Array(items) => {
                return self.array(items, ty, mutable, env, at).map(Local::Sequence);
            }
            ExprKind::Slice(name, lo, hi) => self.borrow(name, false, Some((lo, hi)), env, e.at)?,
            ExprKind::Call(name, args) if matches!(name.as_str(), "slice" | "view" | "edit") => {
                let (source, bounds) = match args.as_slice() {
                    [a] if name != "slice" => (named(a)?, None),
                    [a, lo, hi] => (named(a)?, Some((lo, hi))),
                    _ => return Err(e.at.error("expected array and optional start, end bounds")),
                };
                self.borrow(source, name == "edit", bounds, env, e.at)?
            }
            _ => {
                let expected = if let Some(Annotation::Scalar(t)) = ty {
                    Some(t)
                } else {
                    None
                };
                let mut v = self.expected(e, env, expected)?;
                if ty.is_some_and(|t| t != Annotation::Scalar(v.declared.kind)) {
                    return Err(at.error(format!("incorrect local type: {}", v.declared)));
                }
                // A binding captures the current value, never the mutable slot.
                if mutable || v.mutable || v.declared.kind.tagged() {
                    v = self.emit(at, v.declared, |d| Inst::Copy(d, v.slot));
                    v.mutable = mutable;
                }
                return Ok(Local::Scalar(v));
            }
        };
        if mutable
            || ty.is_some_and(|t| t != Annotation::View(seq.elem, seq.access == Access::Exclusive))
        {
            return Err(at.error("use let with the matching view[T] or edit[T] type"));
        }
        Ok(Local::Sequence(seq))
    }

    fn condition(&mut self, e: &Expr, env: &Env, no: usize) -> Checked<()> {
        let v = self.expr(e, env)?;
        if v.declared.kind != Type::Bool {
            return Err(e.at.error("condition must be bool"));
        }
        self.push(e.at, Inst::Jz(v.slot, no));
        Ok(())
    }

    fn assign(
        &mut self,
        env: &Env,
        name: &str,
        index: Option<&Expr>,
        rhs: &Expr,
        at: Pos,
    ) -> Checked<()> {
        if let Some(i) = index {
            let seq = sequence(env, name, true, at)?;
            let index = self.integer(i, env)?;
            let v = self.expr(rhs, env)?;
            if seq.elem != v.declared.kind {
                return Err(rhs.at.error("incorrect array element type"));
            }
            self.push(i.at, Inst::Store(seq.region, index, v.slot));
        } else {
            let Some(Local::Scalar(dst)) = env.get(name) else {
                return Err(at.error("assignment requires an existing scalar var"));
            };
            if !dst.mutable {
                return Err(at.error(format!("{name} is immutable")));
            }
            let v = self.expected(rhs, env, Some(dst.declared.kind))?;
            if dst.declared.kind != v.declared.kind {
                return Err(rhs.at.error("incorrect assignment type"));
            }
            self.push(at, Inst::Set(dst.slot, v.slot));
        }
        Ok(())
    }

    // Both endpoints are evaluated before the loop. A continue branches to
    // the increment, whereas a while loop continues at the condition itself.
    fn range_loop(
        &mut self,
        mut env: Env,
        name: &str,
        lo: &Expr,
        hi: &Expr,
        body: &Block,
        at: Pos,
    ) -> Checked<()> {
        fresh(&env, name, at)?;
        let int = Range::full(Type::I32);
        let start = self.integer(lo, &env)?;
        let index = self.emit(lo.at, int, |d| Inst::Copy(d, start));
        // Keep an immutable length in the comparison so the true edge
        // also narrows the slice's length. Only mutable bounds need a copy.
        let end = self.expr(hi, &env)?;
        if end.declared.kind != Type::I32 {
            return Err(hi.at.error("expected i32 index or range bound"));
        }
        let limit = if end.mutable {
            self.emit(hi.at, int, |d| Inst::Copy(d, end.slot))
        } else {
            end
        };
        env.insert(name.into(), Local::Scalar(index));
        let head = self.label();
        let next = self.label();
        let done = self.label();
        self.push(at, Inst::Label(head));
        let test = self.emit(at, Range::full(Type::Bool), |d| {
            Inst::Binary(d, Op::Lt, index.slot, limit.slot)
        });
        self.push(at, Inst::Jz(test.slot, done));
        self.block(body, env, Some(Loop { next, done }))?;
        self.push(at, Inst::Label(next));
        let one = self.constant(at, Type::I32, 1);
        let inc = self.emit(at, int, |d| Inst::Binary(d, Op::Add, index.slot, one.slot));
        self.push(at, Inst::Set(index.slot, inc.slot));
        self.push(at, Inst::Jump(head));
        self.push(at, Inst::Label(done));
        Ok(())
    }

    // True means at least one structural path reaches the end of the suite.
    // A loop may always make zero trips for the purposes of return checking.
    fn block(&mut self, block: &Block, mut env: Env, outer: Option<Loop>) -> Checked<bool> {
        use Statement::*;
        let mut falls = true;
        for stmt in &block.statements {
            let at = stmt.at;
            if !falls {
                return Err(at.error("unreachable statement"));
            }
            match &stmt.kind {
                Bind {
                    name,
                    mutable,
                    ty,
                    value,
                } => {
                    fresh(&env, name, at)?;
                    let local = self.bind(&env, *mutable, *ty, value, at)?;
                    env.insert(name.clone(), local);
                }
                Assign(name, index, rhs) => self.assign(&env, name, index.as_ref(), rhs, at)?,
                Pass => {}
                Match(subject, cases) => falls = self.selection(at, subject, cases, &env, outer)?,
                Return(e) => {
                    let result = self.signatures[&self.unit.name].result;
                    let v = self.expected(e, &env, Some(result.kind))?;
                    if v.declared.kind != result.kind {
                        return Err(
                            at.error(format!("return requires {result}, got {}", v.declared))
                        );
                    }
                    self.push(at, Inst::Ret(v.slot));
                    falls = false;
                }
                Break | Continue => {
                    let lp = outer.ok_or_else(|| at.error("break or continue outside loop"))?;
                    self.push(
                        at,
                        Inst::Jump(if matches!(stmt.kind, Break) {
                            lp.done
                        } else {
                            lp.next
                        }),
                    );
                    falls = false;
                }
                Branch(cond, yes, no) => {
                    let alt = self.label();
                    self.condition(cond, &env, alt)?;
                    let left = self.block(yes, env.clone(), outer)?;
                    let join = if left && no.is_some() {
                        let end = self.label();
                        self.push(at, Inst::Jump(end));
                        Some(end)
                    } else {
                        None
                    };
                    self.push(at, Inst::Label(alt));
                    if let Some(no) = no {
                        let right = self.block(no, env.clone(), outer)?;
                        falls = left || right;
                    }
                    if let Some(end) = join {
                        self.push(at, Inst::Label(end));
                    }
                }
                While(cond, body) => {
                    let next = self.label();
                    let done = self.label();
                    self.push(at, Inst::Label(next));
                    self.condition(cond, &env, done)?;
                    if self.block(body, env.clone(), Some(Loop { next, done }))? {
                        self.push(at, Inst::Jump(next));
                    }
                    self.push(at, Inst::Label(done));
                }
                For(name, lo, hi, body) => self.range_loop(env.clone(), name, lo, hi, body, at)?,
            }
        }
        Ok(falls)
    }
}
