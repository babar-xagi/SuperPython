//! Value types are nominal and contain only copyable inline cells. Generic
//! calls select one checked body from the concrete signatures in the catalog.
use super::*;

impl Lower<'_> {
    fn values(&mut self, args: &[Expr], env: &Env) -> Checked<Vec<Scalar>> {
        args.iter().map(|arg| self.expr(arg, env)).collect()
    }

    pub(super) fn generic(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
        expected: Option<Type>,
    ) -> Checked<Scalar> {
        if env.contains_key(name) {
            return Err(at.error("local shadows generic function"));
        }
        let candidates = &self.catalog.generics[name];
        let values = if self.catalog.extended.contains(name) {
            // Infer a bare T from typed siblings or the result context before
            // defaulting literals. Do not evaluate a sibling twice.
            let generic = &self.signatures[&candidates[0]];
            let alternate = &self.signatures[&candidates[1]];
            if args.len() != generic.params.len() {
                return Err(at.error("incorrect generic arguments"));
            }
            let parameter = |i: usize| generic.params[i].1.kind != alternate.params[i].1.kind;
            let inferred = args
                .iter()
                .enumerate()
                .filter(|(i, _)| parameter(*i))
                .find_map(|(_, arg)| self.hint(arg, env))
                .or(if generic.result.kind != alternate.result.kind {
                    expected
                } else {
                    None
                });
            args.iter()
                .enumerate()
                .map(|(i, arg)| {
                    self.expected(
                        arg,
                        env,
                        if parameter(i) {
                            inferred
                        } else {
                            Some(generic.params[i].1.kind)
                        },
                    )
                })
                .collect::<Checked<Vec<_>>>()?
        } else {
            self.values(args, env)?
        };
        let mut matches = self.catalog.generics[name].iter().filter(|key| {
            let sig = &self.signatures[*key];
            sig.params
                .iter()
                .map(|p| p.1.kind)
                .eq(values.iter().map(|v| v.declared.kind))
                && expected.is_none_or(|ty| ty == sig.result.kind)
        });
        let key = matches
            .next()
            .ok_or_else(|| at.error(format!("no matching generic specialization of {name}")))?;
        if matches.next().is_some() {
            return Err(at.error("ambiguous generic call"));
        }
        let result = self.signatures[key].result;
        Ok(self.emit(at, result, |d| {
            Inst::Call(
                d,
                key.clone(),
                values.iter().map(|v| v.slot).collect(),
                args.iter().map(|a| a.at).collect(),
            )
        }))
    }

    pub(super) fn aggregate(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
        expected: Option<Type>,
    ) -> Checked<Scalar> {
        let (base, variant) = name
            .split_once('.')
            .map_or((name, None), |(b, v)| (b, Some(v)));
        if env.contains_key(base) {
            return Err(at.error("local shadows type constructor"));
        }
        let values = self.values(args, env)?;
        let mut candidates = Vec::new();
        for &id in &self.catalog.constructors[base] {
            let layout = &self.catalog.layouts[id];
            if layout.owns_storage() {
                return Err(at.error("owning struct requires a local let binding"));
            }
            if expected.is_some_and(|t| t != Type::Data(id)) {
                continue;
            }
            let tag = match (layout.variants, variant) {
                (true, Some(member)) => {
                    let Some(index) = layout.members.iter().position(|m| m.0 == member) else {
                        return Err(at.error("unknown enum variant"));
                    };
                    if layout.members[index]
                        .1
                        .into_iter()
                        .ne(values.iter().map(|v| v.declared.kind))
                    {
                        continue;
                    }
                    Some(index)
                }
                (false, None) => {
                    if layout
                        .members
                        .iter()
                        .map(|m| m.1.unwrap())
                        .ne(values.iter().map(|v| v.declared.kind))
                    {
                        continue;
                    }
                    None
                }
                _ => return Err(at.error("use a struct constructor or qualified enum variant")),
            };
            candidates.push((id, tag));
        }
        let [(id, tag)] = candidates.as_slice() else {
            return Err(at.error(if candidates.is_empty() {
                "incorrect constructor arguments or result type"
            } else {
                "ambiguous constructor, add a type annotation"
            }));
        };
        let mut fields = Vec::new();
        if let Some(tag) = tag {
            fields.push(self.constant(at, Type::I32, *tag as i32).slot);
        }
        for v in values {
            fields.extend(self.cells(at, v));
        }
        Ok(self.emit(at, Range::full(Type::Data(*id)), |d| {
            Inst::Aggregate(d, fields)
        }))
    }

    // Raw cells are used only between checked projections and repacking.
    // Type identities are never inferred from the underlying bits.
    fn width(&self, ty: Type) -> usize {
        if let Type::Data(id) = ty {
            self.catalog.layouts[id].width
        } else {
            1
        }
    }
    fn cells(&mut self, at: Pos, value: Scalar) -> Vec<Slot> {
        if !matches!(value.declared.kind, Type::Data(_)) {
            return vec![value.slot];
        }
        (0..self.width(value.declared.kind))
            .map(|i| {
                self.emit(at, Range::full(Type::I32), |d| {
                    Inst::Project(d, value.slot, i, Type::I32)
                })
                .slot
            })
            .collect()
    }
    fn read_field(&mut self, at: Pos, src: Slot, i: usize, ty: Type) -> Scalar {
        if matches!(ty, Type::Data(_)) {
            let cells = (i..i + self.width(ty))
                .map(|k| {
                    self.emit(at, Range::full(Type::I32), |d| {
                        Inst::Project(d, src, k, Type::I32)
                    })
                    .slot
                })
                .collect();
            self.emit(at, Range::full(ty), |d| Inst::Aggregate(d, cells))
        } else {
            self.emit(at, Range::full(ty), |d| Inst::Project(d, src, i, ty))
        }
    }
    fn field(&self, at: Pos, ty: Type, name: &str) -> Checked<(usize, Type)> {
        if let Type::Data(id) = ty {
            let layout = &self.catalog.layouts[id];
            if !layout.variants
                && let Some(i) = layout.members.iter().position(|m| m.0 == name)
            {
                let offset = layout.members[..i]
                    .iter()
                    .map(|m| self.width(m.1.unwrap()))
                    .sum();
                return Ok((offset, layout.members[i].1.unwrap()));
            }
            return Err(at.error(format!("unknown field {name} on {}", layout.name)));
        }
        Err(at.error("field access requires a struct"))
    }

    pub(super) fn project(
        &mut self,
        at: Pos,
        base: &Expr,
        name: &str,
        env: &Env,
    ) -> Checked<Scalar> {
        if let ExprKind::Name(src) = &base.kind
            && let Some(Local::Record(id)) = env.get(src)
        {
            return self.record_field(at, src, *id, name, env);
        }
        let value = self.expr(base, env)?;
        let (i, ty) = self.field(at, value.declared.kind, name)?;
        Ok(self.read_field(at, value.slot, i, ty))
    }

    pub(super) fn update(
        &mut self,
        at: Pos,
        name: &str,
        field: &str,
        rhs: &Expr,
        env: &Env,
    ) -> Checked<()> {
        let Some(Local::Scalar(dst)) = env.get(name) else {
            return Err(at.error("expected a local struct"));
        };
        if !dst.mutable {
            return Err(at.error(format!("{name} is immutable")));
        }
        let mut offset = 0;
        let mut ty = dst.declared.kind;
        for member in field.split('.') {
            let (i, next) = self.field(at, ty, member)?;
            offset += i;
            ty = next;
        }
        let value = self.expected(rhs, env, Some(ty))?;
        if value.declared.kind != ty {
            return Err(rhs.at.error("incorrect field type"));
        }
        for (i, v) in self.cells(at, value).into_iter().enumerate() {
            self.push(at, Inst::Update(dst.slot, offset + i, v));
        }
        Ok(())
    }

    pub(super) fn variants(
        &mut self,
        at: Pos,
        v: Scalar,
        cases: &[Case],
        env: &Env,
        outer: Option<Loop>,
    ) -> Checked<bool> {
        let Type::Data(id) = v.declared.kind else {
            unreachable!()
        };
        let layout = &self.catalog.layouts[id];
        if !layout.variants {
            return Err(at.error("match requires an enum"));
        }
        let base = &layout.base;
        let mut seen = HashSet::new();
        let mut wildcard = false;
        let mut arms = Vec::new();
        for case in cases {
            if wildcard {
                return Err(case.at.error("wildcard must be last"));
            }
            if case.variant == "_" {
                if seen.len() == layout.members.len() {
                    return Err(case.at.error("unreachable wildcard"));
                }
                wildcard = true;
                arms.push((case, None, None));
                continue;
            }
            let Some((owner, member)) = case.variant.split_once('.') else {
                return Err(case.at.error("expected qualified variant"));
            };
            let Some(index) = layout
                .members
                .iter()
                .position(|m| m.0 == member && owner == base)
            else {
                return Err(case.at.error(format!("unknown variant for {base}")));
            };
            if !seen.insert(index) {
                return Err(case.at.error("duplicate case"));
            }
            let ty = layout.members[index].1;
            if case.payload != ty.is_some() {
                return Err(case.at.error("incorrect variant payload pattern"));
            }
            arms.push((case, Some(index), ty));
        }
        if !wildcard && seen.len() != layout.members.len() {
            return Err(at.error(format!("non-exhaustive match for {base}")));
        }
        // Exactly one arm must run. The last arm needs no test because
        // constructors are the only source of valid discriminants.
        let tag = self.emit(at, Range::full(Type::I32), |d| {
            Inst::Project(d, v.slot, 0, Type::I32)
        });
        let done = self.label();
        let mut falls = false;
        let mut join = false;
        for (i, (case, index, payload)) in arms.into_iter().enumerate() {
            let last = i + 1 == cases.len();
            let next = self.label();
            if !last {
                let k = self.constant(case.at, Type::I32, index.unwrap() as i32);
                let cond = self.emit(case.at, Range::full(Type::Bool), |d| {
                    Inst::Binary(d, Op::Eq, tag.slot, k.slot)
                });
                self.push(case.at, Inst::Jz(cond.slot, next));
            }
            let mut locals = env.clone();
            if let (Some(n), Some(ty)) = (&case.binding, payload) {
                fresh(env, n, case.at)?;
                let item = self.read_field(case.at, v.slot, 1, ty);
                locals.insert(n.clone(), Local::Scalar(item));
            }
            let open = self.block(&case.body, locals, outer)?;
            falls |= open;
            if !last {
                if open {
                    self.push(case.at, Inst::Jump(done));
                    join = true;
                }
                self.push(case.at, Inst::Label(next));
            }
        }
        if join {
            self.push(at, Inst::Label(done));
        }
        Ok(falls)
    }
}
