//! Each tagged operation produces one discriminator and one payload. Only
//! the selected arm of a match or try may interpret that payload.
use super::*;

impl Lower<'_> {
    pub(super) fn pack(&mut self, at: Pos, ty: Type, present: bool, value: Slot) -> Scalar {
        self.emit(at, Range::full(ty), |d| Inst::Pack(d, present, value))
    }

    pub(super) fn construct(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
        expected: Option<Type>,
    ) -> Checked<Scalar> {
        if name == "none" {
            if !args.is_empty() {
                return Err(at.error("none takes no arguments"));
            }
            let Some(ty @ Type::Option(_)) = expected else {
                return Err(at.error("none() needs an Option[T] context"));
            };
            let zero = self.constant(at, Type::I32, 0);
            return Ok(self.pack(at, ty, false, zero.slot));
        }
        let [arg] = args else {
            return Err(at.error(format!("{name} expects one payload")));
        };
        let hint = match (name, expected) {
            ("some", Some(Type::Option(a))) | ("ok", Some(Type::Result(a, _))) => Some(a.ty()),
            _ => None,
        };
        let v = self.expected(arg, env, hint)?;
        let kind = v.declared.kind;
        let ty = match (name, expected) {
            ("some", _)
                if let Type::Number(n) = kind
                    && n.fits_cell() =>
            {
                Type::Option(Atom::Integer(n))
            }
            ("some", _) => Type::Option(
                kind.primitive()
                    .ok_or_else(|| arg.at.error("some expects a 32-bit cell payload"))?,
            ),
            ("ok", Some(ty @ Type::Result(t, _))) if kind == t.ty() => ty,
            ("err", Some(ty @ Type::Result(_, err)))
                if kind == err.ty()
                    || matches!(kind, Type::Fault(source) if source.propagates_to(err)) =>
            {
                ty
            }
            ("ok" | "err", Some(Type::Result(..))) => {
                return Err(arg.at.error("incorrect Result payload type"));
            }
            _ => return Err(at.error(format!("{name} needs a Result[T, E] context"))),
        };
        Ok(self.pack(at, ty, name != "err", v.slot))
    }

    pub(super) fn checked_math(
        &mut self,
        at: Pos,
        op: Math,
        args: &[Expr],
        env: &Env,
    ) -> Checked<Scalar> {
        let [a, b] = args else {
            return Err(at.error("checked arithmetic expects two i32 operands"));
        };
        let x = self.expr(a, env)?;
        let y = self.expr(b, env)?;
        if x.declared.kind != Type::I32 || y.declared.kind != Type::I32 {
            return Err(at.error("checked arithmetic expects two i32 operands"));
        }
        Ok(
            self.emit(at, Range::full(Type::Result(Atom::I32, op.error())), |d| {
                Inst::CheckedMath(d, op, x.slot, y.slot)
            }),
        )
    }

    pub(super) fn get(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<Scalar> {
        let [source, index] = args else {
            return Err(at.error("get expects an array or view and an index"));
        };
        let seq = match &source.kind {
            ExprKind::Call(name, params) if name == "view" => {
                let [a] = params.as_slice() else {
                    return Err(source.at.error("use view(array) or a named slice in get"));
                };
                self.borrow(named(a)?, false, None, env, source.at)?
            }
            ExprKind::Call(name, _) if name == "__std_vec_view" => self.memory_expr(source, env)?,
            _ => sequence(env, named(source)?, false, source.at)?,
        };
        let i = self.integer(index, env)?;
        self.access(seq, false, at);
        let ty = Type::Option(seq.elem.primitive().expect("scalar array element"));
        Ok(self.emit(at, Range::full(ty), |d| Inst::Get(d, seq.region, i)))
    }

    pub(super) fn propagate(&mut self, at: Pos, inner: &Expr, env: &Env) -> Checked<Scalar> {
        let value = self.expr(inner, env)?;
        let Type::Result(ok, error) = value.declared.kind else {
            return Err(at.error("try requires Result, use match for Option"));
        };
        let result = self.unit.result;
        let target = match result {
            Type::Result(_, target) => target,
            _ => self.signatures[&self.unit.name]
                .failure
                .ok_or_else(|| at.error("try requires a function returning Result"))?,
        };
        if !error.propagates_to(target) {
            return Err(at.error(format!("cannot propagate {error:?} into {target:?}")));
        }
        // An explicit error edge keeps early returns visible to the control
        // flow checker. Standard error codes survive widening into Error.
        let fail = self.label();
        let success = self.label();
        self.push(at, Inst::Jz(value.slot, fail));
        self.push(at, Inst::Jump(success));
        self.push(at, Inst::Label(fail));
        let forwarded = if matches!(result, Type::Handle(_)) {
            self.constant(at, result, 0)
        } else {
            let payload = self.payload(at, value.slot, error);
            self.pack(at, result, false, payload.slot)
        };
        self.cleanup(0)?;
        self.push(at, Inst::Ret(forwarded.slot));
        self.push(at, Inst::Label(success));
        Ok(self.payload(at, value.slot, ok))
    }

    fn payload(&mut self, at: Pos, tagged: Slot, atom: Atom) -> Scalar {
        self.emit(at, Range::full(atom.ty()), |d| {
            Inst::Payload(d, tagged, atom.ty())
        })
    }

    pub(super) fn selection(
        &mut self,
        at: Pos,
        subject: &Expr,
        cases: &[Case],
        env: &Env,
        outer: Option<Loop>,
    ) -> Checked<bool> {
        let v = self.expr(subject, env)?;
        if matches!(v.declared.kind, Type::Data(_)) {
            return self.variants(at, v, cases, env, outer);
        }
        let (yes, no, success, failure) = match v.declared.kind {
            Type::Result(ok, err) => ("ok", "err", ok, Some(err)),
            Type::Option(t) => ("some", "none", t, None),
            _ => return Err(subject.at.error("match requires Result or Option")),
        };
        let mut arms = [None, None];
        for case in cases {
            let index = if case.variant == yes {
                0
            } else if case.variant == no {
                1
            } else {
                return Err(case.at.error(format!("expected case {yes} or {no}")));
            };
            if arms[index].replace(case).is_some() {
                return Err(case.at.error("duplicate case"));
            }
        }
        let [Some(left), Some(right)] = arms else {
            return Err(at.error(format!("non-exhaustive match requires {yes} and {no}")));
        };
        let alt = self.label();
        self.push(at, Inst::Jz(v.slot, alt));
        let falls = self.arm(left, v.slot, Some(success), env, outer)?;
        let end = self.label();
        if falls {
            self.push(at, Inst::Jump(end));
        }
        self.push(at, Inst::Label(alt));
        let other = self.arm(right, v.slot, failure, env, outer)?;
        if falls {
            self.push(at, Inst::Label(end));
        }
        Ok(falls || other)
    }

    fn arm(
        &mut self,
        case: &Case,
        subject: Slot,
        atom: Option<Atom>,
        env: &Env,
        outer: Option<Loop>,
    ) -> Checked<bool> {
        let mut locals = env.clone();
        if let Some(name) = &case.binding {
            fresh(env, name, case.at)?;
            let v = self.payload(case.at, subject, atom.expect("payload pattern"));
            locals.insert(name.clone(), Local::Scalar(v));
        }
        self.block(&case.body, locals, outer)
    }
}
