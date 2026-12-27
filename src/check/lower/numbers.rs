//! Literal context is resolved without emitting or reordering a sibling
//! expression. Runtime evaluation always proceeds left to right.
use super::*;
use crate::numeric::Number;

impl Lower<'_> {
    pub(super) fn int_literal(
        &mut self,
        at: Pos,
        value: i128,
        expected: Option<Type>,
    ) -> Checked<Scalar> {
        if let Some(Type::Number(n)) = expected {
            let (min, max) = n.limits();
            if n.float() {
                return Err(at.error("expected a decimal literal"));
            }
            if !(min..=max).contains(&value) {
                return Err(at.error(format!("integer {value} outside {n:?} range {min}..{max}")));
            }
            return Ok(self.emit(at, Range::full(Type::Number(n)), |d| {
                Inst::Number(d, value as u64)
            }));
        }
        let x = i32::try_from(value).map_err(|_| at.error("literal outside i32"))?;
        Ok(self.constant(at, Type::I32, x))
    }
    pub(super) fn decimal(
        &mut self,
        at: Pos,
        text: &str,
        expected: Option<Type>,
    ) -> Checked<Scalar> {
        let n = match expected {
            Some(Type::Number(n)) => n,
            _ => Number::F64,
        };
        let bits = n.decimal(text, at)?;
        Ok(self.emit(at, Range::full(Type::Number(n)), |d| Inst::Number(d, bits)))
    }
    pub(super) fn hint(&self, e: &Expr, env: &Env) -> Option<Type> {
        match &e.kind {
            ExprKind::Name(n) => {
                if let Some(Local::Scalar(s)) = env.get(n) {
                    Some(s.declared.kind)
                } else {
                    None
                }
            }
            ExprKind::Call(n, _) => self.signatures.get(n).map(|s| s.result.kind),
            ExprKind::Binary(op, a, b) if op.precedence() > 1 => {
                self.hint(a, env).or_else(|| self.hint(b, env))
            }
            _ => None,
        }
    }
    pub(super) fn binary(
        &mut self,
        at: Pos,
        op: Op,
        left: &Expr,
        right: &Expr,
        env: &Env,
        expected: Option<Type>,
    ) -> Checked<Scalar> {
        let cmp = op.precedence() == 1;
        let hint = self
            .hint(left, env)
            .or_else(|| self.hint(right, env))
            .or(if cmp { None } else { expected })
            .filter(|t| matches!(t, Type::Number(_) | Type::I32));
        let a = self.expected(left, env, hint)?;
        let b = self.expected(right, env, Some(a.declared.kind))?;
        if !op.accepts(a.declared.kind, b.declared.kind) {
            if matches!(a.declared.kind, Type::Number(_))
                || matches!(b.declared.kind, Type::Number(_))
            {
                return Err(at.error(format!(
                    "incompatible operands {} {} {}",
                    a.declared,
                    op.symbol(),
                    b.declared
                )));
            }
            return Err(at.error(if cmp {
                "comparison expects i32 operands"
            } else {
                "arithmetic expects i32 operands"
            }));
        }
        let ty = if cmp { Type::Bool } else { a.declared.kind };
        Ok(self.emit(at, Range::full(ty), |d| Inst::Binary(d, op, a.slot, b.slot)))
    }
}
