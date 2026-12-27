//! Lower well-typed statements once. The flow pass checks all reachable
//! executions of these instructions, including later trips around a loop.
use super::*;
mod arena;
mod data;
mod fallible;
mod memory;
mod numbers;
mod records;
mod references;
mod resources;
mod specialize;
mod tagged;
mod transfer;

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
    id: usize,
    region: Region,
    elem: Type,
    access: Access,
}

#[derive(Clone, Copy)]
enum Local {
    Owner(resources::Owner),
    Record(usize),
    Arena(arena::Pool),
    Ref {
        id: usize,
        value: Scalar,
        exclusive: bool,
    },
    Scalar(Scalar),
    Sequence(Sequence),
}
type Env = HashMap<String, Local>;

#[derive(Clone, Copy)]
struct Loop {
    mark: usize,
    next: usize,
    done: usize,
}

struct Lower<'a> {
    catalog: &'a Catalog,
    // A returned shared loan may depend on several caller arguments.
    additional: HashMap<usize, Vec<usize>>,
    inputs: HashMap<usize, usize>,
    signatures: &'a HashMap<String, Signature>,
    unit: Unit,
    positions: Vec<Pos>,
    labels: usize,
    cleanups: Vec<(Expr, Env)>,
    cleaning: bool,
    iterating: Vec<usize>,
    pool_origins: HashMap<Slot, arena::Pool>,
    roots: HashMap<Slot, usize>,
}

pub(super) fn function(
    f: &Function,
    signatures: &HashMap<String, Signature>,
    catalog: &Catalog,
) -> Checked<(Unit, Vec<Pos>)> {
    let sig = &signatures[&f.name];
    let mut lower = Lower {
        catalog,
        additional: HashMap::new(),
        inputs: HashMap::new(),
        signatures,
        unit: Unit {
            native_calls: HashMap::new(),
            handles: HashSet::new(),
            numbers: HashMap::new(),
            origins: sig.origins.iter().map(|i| f.params[*i].0.clone()).collect(),
            data: HashMap::new(),
            cleanup_sites: HashSet::new(),
            regions: HashMap::new(),
            positions: Vec::new(),
            at: f.at,
            public: f.public,
            declared: f.effects.clone(),
            observed: Effects::new(),
            required: Effects::new(),
            memory: HashMap::new(),
            places: Vec::new(),
            loop_bounds: HashMap::new(),
            name: f.name.clone(),
            params: f.params.iter().map(|(_, t)| *t).collect(),
            result: f.result,
            tagged: HashMap::new(),
            slots: 0,
            code: Vec::new(),
        },
        positions: Vec::new(),
        labels: 0,
        cleanups: Vec::new(),
        cleaning: false,
        iterating: Vec::new(),
        pool_origins: HashMap::new(),
        roots: HashMap::new(),
    };
    let mut env = Env::new();
    for (i, (name, range)) in sig.params.iter().enumerate() {
        let arg = lower.emit(f.at, *range, |dst| Inst::Arg(dst, i));
        let local = if let Type::Handle(kind) = range.kind {
            lower.open_owner(f.at, arg, kind, true, None)
        } else if range.kind.memory() {
            let seq = lower.external(f.at, arg, true, None)?;
            lower.inputs.insert(seq.id, i);
            Local::Sequence(seq)
        } else {
            Local::Scalar(arg)
        };
        env.insert(name.clone(), local);
    }
    if lower.block(&f.body, env, None)? {
        if f.result != Type::Unit {
            return Err(f.body.end.error("function must return on every path"));
        }
        let v = lower.constant(f.body.end, Type::Unit, 0);
        lower.push(f.body.end, Inst::Ret(v.slot));
    }
    Ok((lower.unit, lower.positions))
}

fn fresh(env: &Env, name: &str, at: Pos) -> Checked<()> {
    if env.contains_key(name) {
        return Err(at.error(format!("duplicate local {name}")));
    }
    Ok(())
}

fn sequence(env: &Env, name: &str, write: bool, at: Pos) -> Checked<Sequence> {
    let Some(Local::Sequence(seq)) = env.get(name) else {
        return Err(at.error(format!("expected array or slice: {name}")));
    };
    if write && matches!(seq.access, Access::Owned(false) | Access::Shared) {
        return Err(at.error("cannot write to immutable array or shared view"));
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
        if self.cleaning {
            self.unit.cleanup_sites.insert(self.unit.code.len());
        }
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
        let slot = if matches!(declared.kind, Type::Handle(_)) {
            let d = self.reserve(2);
            self.unit.handles.insert(d);
            d
        } else if let Type::Number(n) = declared.kind {
            let d = self.reserve(2);
            self.unit.numbers.insert(d, n);
            d
        } else if matches!(declared.kind, Type::Data(_) | Type::Str) {
            // Four native cells plus an analysis slot for the nominal type.
            let d = self.reserve(5);
            self.unit.data.insert(d, declared.kind);
            d
        } else if declared.kind.memory() {
            let slot = self.reserve(3);
            self.unit.memory.insert(slot, declared.kind);
            slot
        } else if declared.kind.tagged() {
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
            ExprKind::Field(base, name) => self.project(at, base, name, env),
            ExprKind::Call(name, args)
                if self
                    .catalog
                    .constructors
                    .contains_key(name.split('.').next().unwrap()) =>
            {
                self.aggregate(at, name, args, env, expected)
            }
            ExprKind::Call(name, args) if self.transfer_generic(name) => {
                let key = self.transfer_target(at, name, args, env, expected)?;
                if matches!(self.signatures[&key].result.kind, Type::Handle(_)) {
                    return Err(at.error("bind a returned owner before using it"));
                }
                Ok(self.call(at, &key, args, env)?.0)
            }
            ExprKind::Call(name, args) if self.catalog.generics.contains_key(name) => {
                self.generic(at, name, args, env, expected)
            }
            ExprKind::Call(name, _) if name == crate::library::SLICE => {
                Err(at.error("use match or try with text.slice"))
            }
            ExprKind::New(..) | ExprKind::Call(..) if self.fallible(e).is_some() => {
                Err(at.error("bind a new owner with try or match"))
            }
            ExprKind::Try(inner) if let Some(call) = self.fallible(inner) => {
                if call.kind != Type::Str {
                    return Err(at.error("bind a new owner before using it"));
                }
                let Local::Scalar(v) = self.try_native(at, call, env)? else {
                    unreachable!()
                };
                Ok(v)
            }
            ExprKind::Try(inner) => self.propagate(at, inner, env),
            ExprKind::Call(name, args)
                if matches!(name.as_str(), "some" | "none" | "ok" | "err") =>
            {
                self.construct(at, name, args, env, expected)
            }
            ExprKind::Call(name, args) if name == "read" => self.read(at, args, env),
            ExprKind::Call(name, args) if name == "get" => self.get(at, args, env),
            ExprKind::Int(x) => self.int_literal(at, *x, expected),
            ExprKind::Decimal(text) => self.decimal(at, text, expected),
            ExprKind::Text(text) => {
                Ok(self.emit(at, Range::full(Type::Str), |d| Inst::Text(d, text.clone())))
            }
            ExprKind::Bool(x) => Ok(self.constant(at, Type::Bool, i32::from(*x))),
            ExprKind::Name(name) => {
                if let Some(category) = Atom::named(name)
                    && let Some(code) = category.code()
                {
                    return Ok(self.constant(at, category.ty(), code));
                }
                match env.get(name) {
                    Some(Local::Scalar(v)) => {
                        if let Some(&id) = self.roots.get(&v.slot) {
                            self.push(at, Inst::Life(Event::Read(id)));
                        }
                        Ok(*v)
                    }
                    Some(Local::Ref { .. }) => Err(at.error("use read to copy a referenced value")),
                    Some(_) => Err(at.error("an array or slice cannot be used as a scalar")),
                    None => Err(at.error(format!("unknown local {name}"))),
                }
            }
            ExprKind::Binary(op, left, right) => self.binary(at, *op, left, right, env, expected),
            ExprKind::Index(name, _) if matches!(env.get(name),Some(Local::Scalar(v)) if v.declared.kind==Type::Str) => {
                Err(at.error("str indexing is unavailable, use std.text.byte_at or std.text.slice"))
            }
            ExprKind::Index(name, i) => {
                let seq = sequence(env, name, false, at)?;
                let index = self.integer(i, env)?;
                self.access(seq, false, at);
                Ok(self.emit(i.at, Range::full(seq.elem), |d| {
                    Inst::Load(d, seq.region, index)
                }))
            }
            ExprKind::Call(name, args) if name == "len" => {
                let [arg] = args.as_slice() else {
                    return Err(at.error("len expects one argument"));
                };
                if let ExprKind::Name(n) = &arg.kind
                    && let Some(Local::Owner(o)) = env.get(n)
                    && !o.kind.file()
                {
                    return Ok(self.call(at, &o.method("len"), args, env)?.0);
                }
                if !matches!(&arg.kind,ExprKind::Name(n) if matches!(env.get(n),Some(Local::Sequence(_))))
                {
                    let value = self.expr(arg, env)?;
                    if value.declared.kind != Type::Str {
                        return Err(at.error("len expects an array, view or str"));
                    }
                    return Ok(
                        self.emit(at, Range::full(Type::I32), |d| Inst::TextLen(d, value.slot))
                    );
                }
                let seq = sequence(env, named(arg)?, false, at)?;
                self.access(seq, false, at);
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
                if matches!(name.as_str(), "arena_used" | "arena_capacity") {
                    return self.inspect_arena(at, name, args, env);
                }
                if name == "unit" && args.is_empty() {
                    return Ok(self.constant(at, Type::Unit, 0));
                }
                if name == "system_allocator" {
                    return self.allocator(at, args, env);
                }
                if self.signatures.get(name).is_some_and(|s| {
                    s.result.kind.memory() || matches!(s.result.kind, Type::Handle(_))
                }) {
                    return Err(at.error("bind a returned owner or view before using it"));
                }
                Ok(self.call(at, name, args, env)?.0)
            }
            ExprKind::Move(_) => Err(at.error("move requires an owned Buffer destination")),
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
            id: self.place(at, None, false, false, false),
            region: Region {
                indirect: false,
                elem,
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
        if let Some((start, end)) = bounds {
            let lo = self.integer(start, env)?;
            let hi = self.integer(end, env)?;
            let parent = seq.region;
            seq.region.offset = self.reserve(1);
            seq.region.len = self.reserve(1);
            self.push(at, Inst::Slice(seq.region, parent, lo, hi));
        }
        self.access(seq, exclusive, at);
        seq.id = self.place(at, Some(seq.id), exclusive, false, false);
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
        if let ExprKind::Call(name, args) = &e.kind
            && matches!(name.as_str(), "arena" | "custom_allocator")
        {
            if mutable || ty.is_some_and(|t| t != Annotation::Arena) {
                return Err(at.error("use let with an Arena binding"));
            }
            return self.create_arena(at, name, args, env);
        }
        if let Some(o) = self.owner_binding(e, env, mutable, ty)? {
            return Ok(o);
        }
        if let Some(r) = self.reference(e, env, mutable, ty)? {
            return Ok(r);
        }
        if self.is_memory(e, env) {
            let mut seq = self.memory_expr(e, env)?;
            if self.unit.places[seq.id].owner {
                if ty.is_some_and(|t| t != Annotation::Scalar(Type::Buffer)) {
                    return Err(at.error("expected Buffer[i32] binding"));
                }
                seq.access = Access::Owned(mutable);
            } else if mutable
                || ty.is_some_and(|t| {
                    t != Annotation::View(seq.elem, seq.access == Access::Exclusive)
                })
            {
                return Err(at.error("use let with the matching view[T] or edit[T] type"));
            }
            return Ok(Local::Sequence(seq));
        }
        if let ExprKind::Array(items) = &e.kind {
            return self.array(items, ty, mutable, env, at).map(Local::Sequence);
        }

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
        if mutable && v.declared.kind.primitive().is_some() {
            let id = self.place(at, None, false, false, false);
            self.roots.insert(v.slot, id);
        }
        Ok(Local::Scalar(v))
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
            self.access(seq, true, i.at);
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
            if let Some(&id) = self.roots.get(&dst.slot) {
                self.push(at, Inst::Life(Event::Write(id)));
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
        hi: Option<&Expr>,
        body: &Block,
        at: Pos,
    ) -> Checked<()> {
        fresh(&env, name, at)?;
        let int = Range::full(Type::I32);
        let (index, limit, iterator) = if let Some(hi) = hi {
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
            (index, limit, None)
        } else {
            let (owner, limit, fetch) = self.iterator(lo, &env)?;
            (self.constant(at, Type::I32, 0), limit, Some((owner, fetch)))
        };
        self.unit.loop_bounds.insert(index.slot, limit.slot);

        let head = self.label();
        let next = self.label();
        let done = self.label();
        self.push(at, Inst::Label(head));
        let test = self.emit(at, Range::full(Type::Bool), |d| {
            Inst::Binary(d, Op::Lt, index.slot, limit.slot)
        });
        self.push(at, Inst::Jz(test.slot, done));
        let item = if let Some((owner, fetch)) = iterator {
            self.iterating.push(owner.id);
            self.next_item(at, owner, fetch, index.slot, next)?
        } else {
            index
        };
        env.insert(name.into(), Local::Scalar(item));
        self.block(
            body,
            env,
            Some(Loop {
                next,
                done,
                mark: self.cleanups.len(),
            }),
        )?;
        if iterator.is_some() {
            self.iterating.pop();
        }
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
        let mark = self.cleanups.len();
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
                    if self.owning_record(&mut env, name, *mutable, *ty, value)? {
                        continue;
                    }
                    let local = self.bind(&env, *mutable, *ty, value, at)?;
                    env.insert(name.clone(), local);
                }
                FieldSet(name, field, rhs) => self.update(at, name, field, rhs, &env)?,
                Assign(name, index, rhs) => self.assign(&env, name, index.as_ref(), rhs, at)?,
                Pass => {}
                Invoke(call, defer) => self.invoke(call, &env, *defer)?,
                Match(subject, cases) if let Some(call) = self.fallible(subject) => {
                    falls = self.match_native(subject.at, call, cases, &env, outer)?;
                }
                Match(subject, cases) if memory::allocation(subject).is_some() => {
                    falls = self.match_allocation(subject, cases, &env, outer)?;
                }
                Match(subject, cases) => falls = self.selection(at, subject, cases, &env, outer)?,
                Return(e) => {
                    self.return_value(e, &env, at)?;
                    falls = false;
                }
                Break | Continue => {
                    let lp = outer.ok_or_else(|| at.error("break or continue outside loop"))?;
                    self.cleanup(lp.mark)?;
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
                    if self.block(
                        body,
                        env.clone(),
                        Some(Loop {
                            next,
                            done,
                            mark: self.cleanups.len(),
                        }),
                    )? {
                        self.push(at, Inst::Jump(next));
                    }
                    self.push(at, Inst::Label(done));
                }
                For(name, lo, hi, body) => {
                    self.range_loop(env.clone(), name, lo, hi.as_ref(), body, at)?
                }
            }
        }
        if falls {
            self.cleanup(mark)?;
        }
        self.cleanups.truncate(mark);
        Ok(falls)
    }
}
