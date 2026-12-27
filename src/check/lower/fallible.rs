//! Descriptor and owner results are too wide for the scalar Result ABI.
//! Keep the private failure sentinel inside a branch and introduce the
//! checked local only along the success edge.
use super::*;

pub(super) struct Native<'a> {
    symbol: &'a str,
    args: &'a [Expr],
    pub kind: Type,
    error: Atom,
}

impl Lower<'_> {
    pub(super) fn fallible<'a>(&self, e: &'a Expr) -> Option<Native<'a>> {
        let ExprKind::Call(symbol, args) = &e.kind else {
            return None;
        };
        let kind = self.signatures.get(symbol)?.result.kind;
        let error = match kind {
            Type::Handle(Resource::File) => Atom::IoError,
            Type::Handle(_) => Atom::AllocError,
            Type::Str if symbol == crate::library::SLICE => Atom::Bounds,
            _ => return None,
        };
        Some(Native {
            symbol,
            args,
            kind,
            error,
        })
    }

    fn native_branch(&mut self, at: Pos, call: &Native, env: &Env, fail: usize) -> Checked<Scalar> {
        let (value, _) = self.call(at, call.symbol, call.args, env)?;
        let valid = self.emit(at, Range::full(Type::Bool), |d| {
            if call.kind == Type::Str {
                Inst::TextValid(d, value.slot)
            } else {
                Inst::HandleValid(d, value.slot)
            }
        });
        self.push(at, Inst::Jz(valid.slot, fail));
        Ok(value)
    }

    pub(super) fn try_native(&mut self, at: Pos, call: Native, env: &Env) -> Checked<Local> {
        let ty = self.unit.result;
        if !matches!(ty,Type::Result(_,target) if call.error.propagates_to(target)) {
            return Err(at.error(format!(
                "try requires a Result with {:?} or Error",
                call.error
            )));
        }
        let fail = self.label();
        let done = self.label();
        let value = self.native_branch(at, &call, env, fail)?;
        self.push(at, Inst::Jump(done));
        self.push(at, Inst::Label(fail));
        let err = self.constant(at, call.error.ty(), call.error.code().unwrap());
        let result = self.pack(at, ty, false, err.slot);
        self.cleanup(0)?;
        self.push(at, Inst::Ret(result.slot));
        self.push(at, Inst::Label(done));
        Ok(self.open_native(at, value, call.symbol))
    }

    pub(super) fn match_native(
        &mut self,
        at: Pos,
        call: Native,
        cases: &[Case],
        env: &Env,
        outer: Option<Loop>,
    ) -> Checked<bool> {
        let ok = cases.iter().find(|c| c.variant == "ok");
        let err = cases.iter().find(|c| c.variant == "err");
        let (Some(ok), Some(err), 2) = (ok, err, cases.len()) else {
            return Err(at.error("expected both ok and err cases"));
        };
        let fail = self.label();
        let done = self.label();
        let value = self.native_branch(at, &call, env, fail)?;
        let mut yes = env.clone();
        if let Some(n) = &ok.binding {
            fresh(env, n, ok.at)?;
            yes.insert(n.clone(), self.open_native(ok.at, value, call.symbol));
        } else if call.kind != Type::Str {
            return Err(ok.at.error("cannot discard a linear owner"));
        }
        let left = self.block(&ok.body, yes, outer)?;
        if left {
            self.push(at, Inst::Jump(done));
        }
        self.push(at, Inst::Label(fail));
        let mut no = env.clone();
        if let Some(n) = &err.binding {
            fresh(env, n, err.at)?;
            let error = self.constant(at, call.error.ty(), call.error.code().unwrap());
            no.insert(n.clone(), Local::Scalar(error));
        }
        let right = self.block(&err.body, no, outer)?;
        if left {
            self.push(at, Inst::Label(done));
        }
        Ok(left || right)
    }
}
