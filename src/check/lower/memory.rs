//! Storage identities are compile-time facts. A runtime descriptor contains
//! only the data address and element count, never a reference count.
use super::*;

pub(super) fn allocation(e: &Expr) -> Option<&[Expr]> {
    if let ExprKind::Call(name, args) = &e.kind
        && name == "buffer_zeroed"
    {
        Some(args)
    } else {
        None
    }
}

impl Lower<'_> {
    pub(super) fn place(
        &mut self,
        at: Pos,
        parent: Option<usize>,
        exclusive: bool,
        owner: bool,
        input: bool,
    ) -> usize {
        let id = self.unit.places.len();
        if let Some(p) = parent
            && let Some(other) = self.additional.get(&p).cloned()
        {
            self.additional.insert(id, other);
        }
        let root = parent.map_or(id, |p| self.unit.places[p].root);
        self.unit.places.push(Place {
            resource: None,
            arena: None,
            root,
            parent,
            exclusive,
            owner,
            input,
            at,
        });
        self.push(at, Inst::Life(Event::Open(id)));
        id
    }

    pub(super) fn access(&mut self, s: Sequence, write: bool, at: Pos) {
        // Record every possible origin as used here. This extends existing
        // last-use analysis to copies, slices, reborrows and deferred calls.
        if let Some(other) = self.additional.get(&s.id).cloned() {
            for id in other {
                self.push(at, Inst::Life(Event::Read(id)));
            }
        }
        self.push(
            at,
            Inst::Life(if write {
                Event::Write(s.id)
            } else {
                Event::Read(s.id)
            }),
        );
    }

    pub(super) fn consume(&mut self, s: Sequence, at: Pos) -> Checked<()> {
        if !self.unit.places[s.id].owner {
            return Err(at.error("move requires a Buffer owner"));
        }
        let event = if self.cleaning {
            Event::Finish(s.id)
        } else {
            Event::Move(s.id)
        };
        self.push(at, Inst::Life(event));
        Ok(())
    }

    // The base slot names a descriptor. Its third word is an immutable
    // length snapshot, used by the same bounds pass as a stack array.
    pub(super) fn external(
        &mut self,
        at: Pos,
        v: Scalar,
        input: bool,
        parent: Option<usize>,
    ) -> Checked<Sequence> {
        let (elem, access) = match v.declared.kind {
            Type::Buffer => (Type::I32, Access::Owned(false)),
            Type::View(elem, edit) => (
                elem.ty(),
                if edit {
                    Access::Exclusive
                } else {
                    Access::Shared
                },
            ),
            _ => return Err(at.error("expected a memory descriptor")),
        };
        let id = self.place(
            at,
            parent,
            access == Access::Exclusive,
            v.declared.kind == Type::Buffer,
            input,
        );
        self.unit.places[id].arena = self.unit.regions.get(&v.slot).copied();
        let offset = self.constant(at, Type::I32, 0).slot;
        Ok(Sequence {
            id,
            elem,
            access,
            region: Region {
                base: v.slot,
                capacity: i32::MAX as usize,
                indirect: true,
                elem,
                offset,
                len: v.slot + 2,
            },
        })
    }

    pub(super) fn allocator(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<Scalar> {
        let limit = match args {
            [] => self.constant(at, Type::I32, i32::MAX).slot,
            [limit] => self.integer(limit, env)?,
            _ => {
                return Err(
                    at.error("system_allocator expects an optional per-request element limit")
                );
            }
        };
        Ok(self.emit(at, Range::full(Type::Allocator), |d| {
            Inst::Allocator(d, limit)
        }))
    }

    fn allocate(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<Scalar> {
        let [allocator, n] = args else {
            return Err(at.error("buffer_zeroed requires an allocator and count"));
        };
        if let ExprKind::Name(name) = &allocator.kind
            && let Some(Local::Arena(pool)) = env.get(name)
        {
            let count = self.integer(n, env)?;
            return Ok(self.bump(at, *pool, count));
        }
        let alloc = self.expr(allocator, env)?;
        if alloc.declared.kind != Type::Allocator {
            return Err(allocator.at.error("explicit Allocator required"));
        }
        let count = self.integer(n, env)?;
        let v = self.emit(at, Range::full(Type::Buffer), |d| {
            Inst::Allocate(d, alloc.slot, count)
        });
        // Allocation has a separate success flag. A zero-length allocation
        // is successful even though its address is null.
        self.reserve(1);
        Ok(v)
    }

    fn try_allocate(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<Sequence> {
        let ty = self.unit.result;
        if !matches!(ty, Type::Result(_, Atom::AllocError | Atom::Error)) {
            return Err(at.error("try buffer_zeroed requires a Result with AllocError or Error"));
        }
        let v = self.allocate(at, args, env)?;
        let failed = self.label();
        let success = self.label();
        self.push(at, Inst::Jz(v.slot + 3, failed));
        self.push(at, Inst::Jump(success));
        self.push(at, Inst::Label(failed));
        let fault = self.alloc_error(at);
        let err = self.pack(at, ty, false, fault.slot);
        self.cleanup(0)?;
        self.push(at, Inst::Ret(err.slot));
        self.push(at, Inst::Label(success));
        self.external(at, v, false, None)
    }

    fn alloc_error(&mut self, at: Pos) -> Scalar {
        self.constant(at, Atom::AllocError.ty(), Atom::AllocError.code().unwrap())
    }

    pub(super) fn match_allocation(
        &mut self,
        e: &Expr,
        cases: &[Case],
        env: &Env,
        outer: Option<Loop>,
    ) -> Checked<bool> {
        let v = self.allocate(e.at, allocation(e).unwrap(), env)?;
        let ok = cases.iter().find(|c| c.variant == "ok");
        let err = cases.iter().find(|c| c.variant == "err");
        let (Some(ok), Some(err), 2) = (ok, err, cases.len()) else {
            return Err(e
                .at
                .error("allocation match requires one ok and one err case"));
        };
        let name = ok
            .binding
            .as_ref()
            .ok_or_else(|| ok.at.error("cannot discard a Buffer owner"))?;
        fresh(env, name, ok.at)?;
        let failed = self.label();
        let end = self.label();
        self.push(e.at, Inst::Jz(v.slot + 3, failed));
        let mut yes = env.clone();
        yes.insert(
            name.clone(),
            Local::Sequence(self.external(ok.at, v, false, None)?),
        );
        let left = self.block(&ok.body, yes, outer)?;
        if left {
            self.push(ok.at, Inst::Jump(end));
        }
        self.push(err.at, Inst::Label(failed));
        let mut no = env.clone();
        if let Some(name) = &err.binding {
            fresh(env, name, err.at)?;
            no.insert(name.clone(), Local::Scalar(self.alloc_error(err.at)));
        }
        let right = self.block(&err.body, no, outer)?;
        if left {
            self.push(e.at, Inst::Label(end));
        }
        Ok(left || right)
    }

    pub(super) fn is_memory(&self, e: &Expr, env: &Env) -> bool {
        match &e.kind {
            ExprKind::Move(_) | ExprKind::Slice(..) => true,
            ExprKind::Try(inner) => allocation(inner).is_some(),
            ExprKind::Name(n) => matches!(env.get(n), Some(Local::Sequence(_))),
            ExprKind::Call(n, _) => {
                matches!(n.as_str(), "view" | "edit" | "slice")
                    || self
                        .signatures
                        .get(n)
                        .is_some_and(|s| s.result.kind.memory())
            }
            _ => false,
        }
    }

    pub(super) fn memory_expr(&mut self, e: &Expr, env: &Env) -> Checked<Sequence> {
        let at = e.at;
        match &e.kind {
            ExprKind::Move(name) => {
                let mut s = sequence(env, name, false, at)?;
                self.consume(s, at)?;
                s.id = self.place(at, None, false, true, false);
                self.unit.places[s.id].arena = self.unit.regions.get(&s.region.base).copied();
                Ok(s)
            }
            ExprKind::Name(name) => {
                let s = sequence(env, name, false, at)?;
                if s.access != Access::Shared {
                    return Err(
                        at.error("use move for Buffer or explicitly borrow with view or edit")
                    );
                }
                self.borrow(name, false, None, env, at)
            }
            ExprKind::Try(inner) if allocation(inner).is_some() => {
                self.try_allocate(at, allocation(inner).unwrap(), env)
            }
            ExprKind::Slice(name, lo, hi) => self.borrow(name, false, Some((lo, hi)), env, at),
            ExprKind::Call(name, args) if matches!(name.as_str(), "view" | "edit" | "slice") => {
                let (source, bounds) = match args.as_slice() {
                    [a] if name != "slice" => (named(a)?, None),
                    [a, lo, hi] => (named(a)?, Some((lo, hi))),
                    _ => return Err(at.error("expected array and optional start, end bounds")),
                };
                self.borrow(source, name == "edit", bounds, env, at)
            }
            ExprKind::Call(name, args) => {
                let (v, origin) = self.call(at, name, args, env)?;
                let s = self.external(at, v, false, origin.first().copied())?;
                if origin.len() > 1 {
                    self.additional.insert(s.id, origin[1..].to_vec());
                }
                Ok(s)
            }
            _ => Err(at.error("expected a Buffer or borrowed view")),
        }
    }

    fn describe(&mut self, at: Pos, seq: Sequence, ty: Type) -> Checked<Scalar> {
        match ty {
            Type::Buffer if self.unit.regions.contains_key(&seq.region.base) => {
                return Err(at.error(
                    "region owner cannot escape to a function or return value, pass a view or edit",
                ));
            }
            Type::Buffer if self.unit.places[seq.id].owner => {}
            Type::View(t, edit)
                if seq.elem == t.ty()
                    && seq.access
                        == if edit {
                            Access::Exclusive
                        } else {
                            Access::Shared
                        } => {}
            _ => return Err(at.error("incorrect owner or borrow type")),
        }
        Ok(self.emit(at, Range::full(ty), |d| Inst::Describe(d, seq.region)))
    }

    pub(super) fn call(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
    ) -> Checked<(Scalar, Vec<usize>)> {
        self.call_typed(at, name, args, env, None)
    }

    pub(super) fn call_typed(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
        result: Option<Type>,
    ) -> Checked<(Scalar, Vec<usize>)> {
        let sig = self
            .signatures
            .get(name)
            .filter(|_| !env.contains_key(name))
            .ok_or_else(|| at.error(format!("unknown function {name}")))?;
        if sig.params.len() != args.len() {
            return Err(at.error("incorrect arguments"));
        }
        let library = crate::library::lookup(name);
        let owner = match args.first().map(|a| &a.kind) {
            Some(ExprKind::Name(n) | ExprKind::Move(n))
                if let Some(Local::Owner(o)) = env.get(n) =>
            {
                Some(*o)
            }
            _ => None,
        };
        if let Some(f) = library
            && f.name == "reserve"
            && let Some(o) = owner
            && let Some(pool) = o.pool
            && f.module == o.kind.module()
        {
            self.owner_argument(name, &args[0], env, o.kind)?;
            let result =
                self.collection_storage(at, o.kind, pool, &args[1], env, Some(o.value.slot))?;
            return Ok((result, Vec::new()));
        }
        let kind = match result {
            Some(Type::Handle(k)) => Some(k),
            _ => owner.map(|o| o.kind),
        };
        let specialized = if library.is_some()
            && let Some(k) = kind
        {
            Some(sig.specialize(at, name, k)?)
        } else {
            None
        };
        let sig = specialized.as_ref().unwrap_or(sig);
        let mut slots = Vec::new();
        let mut loans = Vec::new();
        let mut borrowed_owners = Vec::new();
        let mut moves = Vec::new();
        let mut origins = Vec::new();
        for (index, (arg, (param, expected))) in args.iter().zip(&sig.params).enumerate() {
            let ty = expected.kind;
            let v = if let Type::Handle(kind) = ty
                && library.is_none()
            {
                let value = self.transfer(arg, env, kind)?;
                // The move is pending until all later arguments succeed.
                moves.push(self.resource_place(arg.at, kind));
                value
            } else if let Type::Handle(kind) = ty {
                let owner = self.owner_argument(name, arg, env, kind)?;
                if matches!(arg.kind, ExprKind::Name(_)) && index + 1 < args.len() {
                    borrowed_owners.push(owner.id);
                }
                if sig.result.kind.memory() {
                    origins.push(owner.id);
                }
                owner.value
            } else if ty.memory() {
                let s = match (&arg.kind, ty) {
                    (ExprKind::Move(n), Type::Buffer) => sequence(env, n, false, arg.at)?,
                    (ExprKind::Name(n), Type::View(_, write)) => {
                        let source = sequence(env, n, false, arg.at)?;
                        if matches!(source.access, Access::Owned(_)) {
                            return Err(arg
                                .at
                                .error("use explicit view or edit for a borrowed argument"));
                        }
                        self.borrow(n, write, None, env, arg.at)?
                    }
                    _ => self.memory_expr(arg, env)?,
                };
                let desc = self.describe(arg.at, s, ty)?;
                if ty == Type::Buffer {
                    self.consume(s, arg.at)?;
                    moves.push(self.place(arg.at, None, false, true, false));
                } else {
                    if sig.origins.contains(&index) {
                        origins.push(s.id);
                        if let Some(extra) = self.additional.get(&s.id) {
                            origins.extend_from_slice(extra);
                        }
                    }
                    loans.push(s);
                }
                desc
            } else {
                self.expected(arg, env, Some(ty))?
            };
            if v.declared.kind != ty {
                let name = crate::library::lookup(name)
                    .map(|f| f.qualified())
                    .unwrap_or_else(|| name.to_owned());
                return Err(arg.at.error(format!(
                    "{name}.{param} requires {expected}, got {}",
                    v.declared
                )));
            }
            slots.push(v.slot);
        }
        // Keep all loans live through argument evaluation. A transfer cannot
        // be stranded by a later fallible argument.
        for s in &loans {
            self.access(*s, s.access == Access::Exclusive, at);
        }
        // A nested call in a later argument may consume an earlier
        // receiver. Its native word must remain live until the call.
        for id in borrowed_owners {
            self.push(at, Inst::Life(Event::Read(id)));
        }
        for id in moves {
            self.push(at, Inst::Life(Event::Move(id)));
        }
        let result = self.emit(at, sig.result, |d| {
            Inst::Call(d, name.into(), slots, args.iter().map(|a| a.at).collect())
        });
        if let Some(sig) = specialized {
            self.unit.native_calls.insert(result.slot, sig);
        }
        for s in &loans {
            if s.access == Access::Exclusive && !s.region.indirect {
                self.push(at, Inst::Forget(s.region));
            }
        }
        origins.sort_unstable();
        origins.dedup();
        Ok((result, origins))
    }

    pub(super) fn return_value(&mut self, e: &Expr, env: &Env, at: Pos) -> Checked<()> {
        let result = self.signatures[&self.unit.name].result;
        let mut keep = None;
        let v = if let Type::Handle(kind) = result.kind {
            if let Some(fault) = self.signatures[&self.unit.name].failure {
                self.owner_result(e, env, kind, fault)?
            } else {
                self.transfer(e, env, kind)?
            }
        } else if result.kind.memory() {
            let s = self.memory_expr(e, env)?;
            let v = self.describe(at, s, result.kind)?;
            if result.kind == Type::Buffer {
                self.consume(s, at)?;
            } else {
                let allowed = &self.signatures[&self.unit.name].origins;
                for id in
                    std::iter::once(&s.id).chain(self.additional.get(&s.id).into_iter().flatten())
                {
                    let root = self.unit.places[*id].root;
                    if !self.unit.places[root].input || self.unit.places[root].owner {
                        return Err(at.error("cannot return a view of local or owned storage"));
                    }
                    if !allowed.contains(&self.inputs[&root]) {
                        return Err(at.error("returned view exceeds declared borrow origins"));
                    }
                }
                keep = Some(s);
            }
            v
        } else {
            self.expected(e, env, Some(result.kind))?
        };
        if v.declared.kind != result.kind {
            return Err(at.error(format!("return requires {result}, got {}", v.declared)));
        }
        // A deferred write may touch local storage. Freeze the outgoing
        // scalar before running any cleanup that could change its slot.
        let v = if v.mutable && !self.cleanups.is_empty() {
            self.emit(at, v.declared, |d| Inst::Copy(d, v.slot))
        } else {
            v
        };
        self.cleanup(0)?;
        if let Some(s) = keep {
            self.access(s, false, at);
        }
        self.push(at, Inst::Ret(v.slot));
        Ok(())
    }

    pub(super) fn invoke(&mut self, e: &Expr, env: &Env, defer: bool) -> Checked<()> {
        let ExprKind::Call(name, args) = &e.kind else {
            return Err(e.at.error("expected direct unit call"));
        };
        if defer {
            if name != "reset"
                && name != "write"
                && name != "release"
                && !self
                    .signatures
                    .get(name)
                    .is_some_and(|s| s.result.kind == Type::Unit)
            {
                return Err(e.at.error("defer requires a non-failing unit call"));
            }
            for a in args {
                match &a.kind {
                    ExprKind::Move(n) => {
                        if let Some(Local::Owner(owner)) = env.get(n) {
                            self.check_iteration(owner.id, a.at)?;
                            self.push(a.at, Inst::Life(Event::Lock(owner.id)));
                            continue;
                        }
                        let s = match env.get(n) {
                            Some(Local::Arena(pool)) if name == "release" => pool.owner,
                            _ => sequence(env, n, false, a.at)?,
                        };
                        if !self.unit.places[s.id].owner {
                            return Err(a.at.error("only Buffer can be deferred by move"));
                        }
                        self.push(a.at, Inst::Life(Event::Lock(s.id)));
                    }
                    ExprKind::Name(n) if let Some(Local::Owner(owner)) = env.get(n) => {
                        self.check_iteration(owner.id, a.at)?;
                    }
                    ExprKind::Name(n) if env.contains_key(n) => {}
                    _ => {
                        return Err(a
                            .at
                            .error("defer arguments must be local names or move owner"));
                    }
                }
            }
            self.cleanups.push((e.clone(), env.clone()));
        } else if name == "reset" {
            self.reset(e.at, args, env)?;
        } else if name == "write" {
            self.write(e.at, args, env)?;
        } else if name == "release" {
            let [
                Expr {
                    kind: ExprKind::Move(n),
                    ..
                },
            ] = args.as_slice()
            else {
                return Err(e.at.error("release requires move owner"));
            };
            if let Some(Local::Owner(owner)) = env.get(n) {
                if owner.kind.file() {
                    return Err(e.at.error("use fs.close(move file) and handle its Result"));
                }
                self.call(e.at, &owner.method("release"), args, env)?;
                return Ok(());
            }
            let s = match env.get(n) {
                Some(Local::Arena(pool)) => pool.owner,
                _ => sequence(env, n, false, e.at)?,
            };
            self.consume(s, e.at)?;
            if let Some(Local::Arena(pool)) = env.get(n)
                && let Some(loan) = pool.loan
            {
                self.push(e.at, Inst::Life(Event::Write(loan)));
                self.push(e.at, Inst::Retire(s.region.base));
                return Ok(());
            }
            // Only the arena owns the mapping. A child release ends its
            // lifetime without unmapping storage belonging to its siblings.
            if self.unit.regions.contains_key(&s.region.base) {
                self.push(e.at, Inst::Retire(s.region.base));
            } else {
                self.push(e.at, Inst::Release(s.region.base));
            }
        } else {
            let v = self.expr(e, env)?;
            if v.declared.kind != Type::Unit {
                return Err(e.at.error("standalone call must return unit"));
            }
        }
        Ok(())
    }

    pub(super) fn cleanup(&mut self, mark: usize) -> Checked<()> {
        // The same registration can feed multiple outgoing edges. Only the
        // enclosing block pops it after all paths have been lowered.
        for i in (mark..self.cleanups.len()).rev() {
            let (e, env) = self.cleanups[i].clone();
            self.cleaning = true;
            self.invoke(&e, &env, false)?;
            self.cleaning = false;
        }
        Ok(())
    }
}
