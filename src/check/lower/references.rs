//! Local scalar references reuse their target slot. They cannot escape
//! their function or appear in an aggregate, so no raw address is exposed.
use super::*;

impl Lower<'_> {
    pub(super) fn reference(
        &mut self,
        e: &Expr,
        env: &Env,
        mutable: bool,
        ty: Option<Annotation>,
    ) -> Checked<Option<Local>> {
        let at = e.at;
        let (parent, value, exclusive) = match &e.kind {
            ExprKind::Call(name, args) if matches!(name.as_str(), "ref" | "mutref") => {
                let [arg] = args.as_slice() else {
                    return Err(at.error("reference requires one local place"));
                };
                let Some(Local::Scalar(v)) = env.get(named(arg)?) else {
                    return Err(at.error("expected local scalar"));
                };
                let exclusive = name == "mutref";
                if v.declared.kind.primitive().is_none() {
                    return Err(at.error("only i32 and bool can be referenced"));
                }
                if exclusive && !v.mutable {
                    return Err(at.error("mutref requires a mutable local"));
                }
                let root = if let Some(&id) = self.roots.get(&v.slot) {
                    id
                } else {
                    // Immutable scalar aliases may share a slot. No writes
                    // are possible, so a shared reference needs no lock.
                    self.place(at, None, false, false, false)
                };
                (root, *v, exclusive)
            }
            ExprKind::Name(n) if matches!(env.get(n), Some(Local::Ref { .. })) => {
                let Local::Ref {
                    id,
                    value,
                    exclusive,
                } = env[n]
                else {
                    unreachable!()
                };
                if exclusive {
                    return Err(at.error("cannot copy mutref"));
                }
                (id, value, false)
            }
            _ => return Ok(None),
        };
        if mutable || ty.is_some_and(|t| t != Annotation::Reference(value.declared.kind, exclusive))
        {
            return Err(at.error("expected immutable binding with matching reference type"));
        }
        self.push(
            at,
            Inst::Life(if exclusive {
                Event::Write(parent)
            } else {
                Event::Read(parent)
            }),
        );
        let id = self.place(at, Some(parent), exclusive, false, false);
        Ok(Some(Local::Ref {
            id,
            value,
            exclusive,
        }))
    }

    pub(super) fn read(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<Scalar> {
        let [arg] = args else {
            return Err(at.error("read expects a reference"));
        };
        let Some(Local::Ref { id, value, .. }) = env.get(named(arg)?) else {
            return Err(at.error("read expects a reference"));
        };
        self.push(at, Inst::Life(Event::Read(*id)));
        Ok(self.emit(at, value.declared, |d| Inst::Copy(d, value.slot)))
    }

    pub(super) fn write(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<()> {
        let [arg, rhs] = args else {
            return Err(at.error("write expects a mutref and value"));
        };
        let Some(Local::Ref {
            id,
            value,
            exclusive: true,
        }) = env.get(named(arg)?)
        else {
            return Err(at.error("write requires mutref"));
        };
        let v = self.expr(rhs, env)?;
        if v.declared.kind != value.declared.kind {
            return Err(rhs.at.error("incorrect write type"));
        }
        self.push(at, Inst::Life(Event::Write(*id)));
        self.push(at, Inst::Set(value.slot, v.slot));
        Ok(())
    }
}
