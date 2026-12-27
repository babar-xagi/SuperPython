//! Specialization reads source types without evaluating arguments. Once a
//! target is known, normal argument lowering performs each move exactly once.
use super::*;

impl Lower<'_> {
    pub(super) fn owner_result(
        &mut self,
        e: &Expr,
        env: &Env,
        kind: Resource,
        fault: Atom,
    ) -> Checked<Scalar> {
        if let ExprKind::Call(tag, args) = &e.kind
            && let [value] = args.as_slice()
        {
            if tag == "ok" {
                return self.transfer(value, env, kind);
            }
            if tag == "err" && self.expr(value, env)?.declared.kind == fault.ty() {
                return Ok(self.constant(e.at, Type::Handle(kind), 0));
            }
        }
        Err(e
            .at
            .error(format!("expected ok(move owner) or err({fault:?})")))
    }

    pub(super) fn transfer_generic(&self, name: &str) -> bool {
        self.catalog.generics.get(name).is_some_and(|variants| {
            let sig = &self.signatures[&variants[0]];
            sig.params
                .iter()
                .any(|(_, r)| matches!(r.kind, Type::Handle(_)))
                || matches!(sig.result.kind, Type::Handle(_))
        })
    }

    pub(super) fn transfer_target(
        &self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
        expected: Option<Type>,
    ) -> Checked<String> {
        if env.contains_key(name) {
            return Err(at.error("local shadows generic function"));
        }
        let mut candidates = self.catalog.generics[name].iter().filter(|key| {
            let sig = &self.signatures[*key];
            sig.params.len() == args.len()
                && expected.is_none_or(|t| t == sig.result.kind)
                && args.iter().zip(&sig.params).all(|(a, (_, param))| {
                    let hint = match &a.kind {
                        ExprKind::Move(n) if let Some(Local::Owner(o)) = env.get(n) => {
                            Some(Type::Handle(o.kind))
                        }
                        ExprKind::Bool(_) => Some(Type::Bool),
                        ExprKind::Int(_) if matches!(param.kind, Type::Number(_)) => {
                            Some(param.kind)
                        }
                        ExprKind::Int(_) => Some(Type::I32),
                        ExprKind::Call(..) => None, // resolve after specialization
                        _ => self.hint(a, env),
                    };
                    hint.is_none_or(|t| t == param.kind)
                })
        });
        let first = candidates
            .next()
            .ok_or_else(|| at.error("no matching generic owner specialization"))?;
        if candidates.next().is_some() {
            return Err(at.error("ambiguous generic owner specialization"));
        }
        Ok(first.clone())
    }

    // Only system owners can cross the call boundary. Region provenance
    // must stay in the function which owns the backing pool and its cursor.
    pub(super) fn transfer(&mut self, e: &Expr, env: &Env, kind: Resource) -> Checked<Scalar> {
        let ExprKind::Move(n) = &e.kind else {
            return Err(e.at.error("owner transfer requires move"));
        };
        let Some(Local::Owner(o)) = env.get(n) else {
            return Err(e.at.error("expected a linear owner"));
        };
        if o.kind != kind {
            return Err(e
                .at
                .error(format!("owner transfer requires {kind}, got {}", o.kind)));
        }
        if o.pool.is_some() {
            return Err(e.at.error("region collection cannot escape its allocator"));
        }
        self.take_owner(*o, e.at)?;
        Ok(o.value)
    }
}
