//! Text slices keep the literal's static backing. A negative length is
//! private to the checked branch and can never become a user-visible str.
use super::*;
use crate::library::SLICE;

pub(super) fn slice_call(e: &Expr) -> Option<&[Expr]> {
    if let ExprKind::Call(name, args) = &e.kind
        && name == SLICE
    {
        Some(args)
    } else {
        None
    }
}

impl Lower<'_> {
    fn slice_branch(&mut self, at: Pos, args: &[Expr], env: &Env, fail: usize) -> Checked<Scalar> {
        let (value, _) = self.call(at, SLICE, args, env)?;
        let valid = self.emit(at, Range::full(Type::Bool), |d| {
            Inst::TextValid(d, value.slot)
        });
        self.push(at, Inst::Jz(valid.slot, fail));
        Ok(value)
    }
    pub(super) fn try_slice(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<Scalar> {
        let ty = self.unit.result;
        if !matches!(ty, Type::Result(_, Atom::Bounds | Atom::Error)) {
            return Err(at.error("try text.slice needs a Result with Bounds or Error"));
        }
        let fail = self.label();
        let done = self.label();
        let value = self.slice_branch(at, args, env, fail)?;
        self.push(at, Inst::Jump(done));
        self.push(at, Inst::Label(fail));
        let err = self.constant(at, Atom::Bounds.ty(), Atom::Bounds.code().unwrap());
        let result = self.pack(at, ty, false, err.slot);
        self.cleanup(0)?;
        self.push(at, Inst::Ret(result.slot));
        self.push(at, Inst::Label(done));
        Ok(value)
    }
    pub(super) fn match_slice(
        &mut self,
        at: Pos,
        args: &[Expr],
        cases: &[Case],
        env: &Env,
        outer: Option<Loop>,
    ) -> Checked<bool> {
        let ok = cases.iter().find(|c| c.variant == "ok");
        let err = cases.iter().find(|c| c.variant == "err");
        let (Some(ok), Some(err), 2) = (ok, err, cases.len()) else {
            return Err(at.error("text.slice requires both ok and err cases"));
        };
        let fail = self.label();
        let done = self.label();
        let value = self.slice_branch(at, args, env, fail)?;
        let mut yes = env.clone();
        if let Some(n) = &ok.binding {
            fresh(env, n, ok.at)?;
            yes.insert(n.clone(), Local::Scalar(value));
        }
        let left = self.block(&ok.body, yes, outer)?;
        if left {
            self.push(at, Inst::Jump(done));
        }
        self.push(at, Inst::Label(fail));
        let mut no = env.clone();
        if let Some(n) = &err.binding {
            fresh(env, n, err.at)?;
            let bounds = self.constant(at, Atom::Bounds.ty(), Atom::Bounds.code().unwrap());
            no.insert(n.clone(), Local::Scalar(bounds));
        }
        let right = self.block(&err.body, no, outer)?;
        if left {
            self.push(at, Inst::Label(done));
        }
        Ok(left || right)
    }
}
