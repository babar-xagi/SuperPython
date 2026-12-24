//! Local records with linear fields are split into existing owner places.
//! No descriptor passes through the copyable aggregate ABI. Moving a
//! record transfers every field, preserving the region of each buffer.
use super::*;

impl Lower<'_> {
    pub(super) fn owning_record(
        &mut self,
        env: &mut Env,
        name: &str,
        mutable: bool,
        ty: Option<Annotation>,
        value: &Expr,
    ) -> Checked<bool> {
        let at = value.at;
        let (id, items) = match &value.kind {
            ExprKind::Call(ctor, args)
                if let Some(ids) = self.catalog.constructors.get(ctor)
                    && self.catalog.layouts[ids[0]].owns_storage() =>
            {
                if env.contains_key(ctor) {
                    return Err(at.error("local shadows type constructor"));
                }
                (ids[0], args.clone())
            }
            ExprKind::Move(src) if let Some(Local::Record(id)) = env.get(src) => {
                let items = self.catalog.layouts[*id]
                    .members
                    .iter()
                    .map(|(field, kind)| {
                        let key = format!("{src}.{field}");
                        let kind = if *kind == Some(Type::Buffer) {
                            ExprKind::Move(key)
                        } else {
                            ExprKind::Name(key)
                        };
                        Expr { at, kind }
                    })
                    .collect();
                (*id, items)
            }
            ExprKind::Name(src) if matches!(env.get(src), Some(Local::Record(_))) => {
                return Err(at.error("an owning struct requires move"));
            }
            _ => return Ok(false),
        };
        if mutable || ty.is_some_and(|t| t != Annotation::Scalar(Type::Data(id))) {
            return Err(at.error("use let with the matching owning struct type"));
        }
        let layout = &self.catalog.layouts[id];
        if layout.members.len() != items.len() {
            return Err(at.error("incorrect owning struct arguments"));
        }
        let mut fields = Vec::new();
        for ((field, kind), item) in layout.members.iter().zip(&items) {
            let ty = kind.unwrap();
            if ty == Type::Buffer && !matches!(item.kind, ExprKind::Move(_)) {
                return Err(item.at.error("Buffer field requires explicit move"));
            }
            let local = self.bind(env, false, Some(Annotation::Scalar(ty)), item, item.at)?;
            fields.push((format!("{name}.{field}"), local));
        }
        env.extend(fields);
        env.insert(name.into(), Local::Record(id));
        Ok(true)
    }

    pub(super) fn record_field(
        &mut self,
        at: Pos,
        src: &str,
        id: usize,
        field: &str,
        env: &Env,
    ) -> Checked<Scalar> {
        // Scalar projection requires an intact record. Individual remaining
        // owners can still be extracted or released after a partial move.
        for (member, kind) in &self.catalog.layouts[id].members {
            if *kind == Some(Type::Buffer) {
                let seq = sequence(env, &format!("{src}.{member}"), false, at)?;
                self.access(seq, false, at);
            }
        }
        match env.get(&format!("{src}.{field}")) {
            Some(Local::Scalar(v)) => Ok(*v),
            Some(_) => Err(at.error("move the Buffer field into a local before use")),
            None => Err(at.error("unknown field on owning struct")),
        }
    }
}
