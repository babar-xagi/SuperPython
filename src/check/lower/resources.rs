//! Native words never become ordinary scalars. A successful constructor
//! creates one place. Moving that place transfers its rights without copying
//! the underlying buffer or file descriptor.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Owner {
    pub id: usize,
    pub value: Scalar,
    pub kind: Resource,
    pub pool: Option<arena::Pool>,
    // Collection writes need var. File rights come from the open operation.
    writable: bool,
}

impl Owner {
    pub(super) fn method(self, method: &str) -> String {
        let module = self.kind.module();
        format!("__std_{module}_{method}")
    }
}

impl Lower<'_> {
    pub(super) fn resource_place(&mut self, at: Pos, kind: Resource) -> usize {
        let id = self.place(at, None, false, true, false);
        self.unit.places[id].resource = Some(kind);
        id
    }
    pub(super) fn owner_binding(
        &mut self,
        e: &Expr,
        env: &Env,
        mutable: bool,
        ty: Option<Annotation>,
    ) -> Checked<Option<Local>> {
        let mut owner = match &e.kind {
            ExprKind::Try(inner)
                if let Some(mut call) = self.fallible(inner)
                    && call.kind != Type::Str =>
            {
                if !matches!(inner.kind, ExprKind::New(..))
                    && call.standard
                    && let Some(Annotation::Scalar(Type::Handle(k))) = ty
                    && let Type::Handle(original) = call.kind
                    && !k.file()
                    && k.module() == original.module()
                {
                    call.kind = Type::Handle(k);
                }
                let Local::Owner(o) = self.try_native(e.at, call, env)? else {
                    unreachable!()
                };
                o
            }
            ExprKind::Move(n) if let Some(Local::Owner(old)) = env.get(n) => {
                self.take_owner(*old, e.at)?;
                let id = self.resource_place(e.at, old.kind);
                self.unit.places[id].arena = old.pool.map(|p| p.owner.id);
                Owner { id, ..*old }
            }
            ExprKind::Call(name, args) if crate::library::lookup(name).is_none() => {
                if self.fallible(e).is_some() {
                    return Err(e.at.error("bind a new owner with try or match"));
                }
                let expected = if let Some(Annotation::Scalar(t)) = ty {
                    Some(t)
                } else {
                    None
                };
                let key = if self.transfer_generic(name) {
                    self.transfer_target(e.at, name, args, env, expected)?
                } else {
                    name.clone()
                };
                let Some(Type::Handle(kind)) = self.signatures.get(&key).map(|s| s.result.kind)
                else {
                    return Ok(None);
                };
                let (value, _) = self.call(e.at, &key, args, env)?;
                let Local::Owner(o) = self.open_owner(e.at, value, kind, mutable, None) else {
                    unreachable!()
                };
                o
            }
            ExprKind::Name(n) if matches!(env.get(n), Some(Local::Owner(_))) => {
                return Err(e.at.error("linear owner requires move"));
            }
            _ => return Ok(None),
        };
        if ty.is_some_and(|t| {
            t != Annotation::Scalar(Type::Handle(owner.kind))
                && !(owner.kind.file() && t == Annotation::File)
        }) {
            return Err(e.at.error("owner type does not match binding"));
        }
        if !owner.kind.file() {
            owner.writable = mutable;
        }
        Ok(Some(Local::Owner(owner)))
    }

    pub(super) fn open_owner(
        &mut self,
        at: Pos,
        value: Scalar,
        kind: Resource,
        mutable: bool,
        pool: Option<arena::Pool>,
    ) -> Local {
        let id = self.resource_place(at, kind);
        self.unit.places[id].arena = pool.map(|p| p.owner.id);
        Local::Owner(Owner {
            id,
            value,
            kind,
            pool,
            writable: if kind.file() {
                kind == Resource::Writer
            } else {
                mutable
            },
        })
    }

    pub(super) fn check_iteration(&self, id: usize, at: Pos) -> Checked<()> {
        if self.iterating.contains(&id) && !self.cleaning {
            return Err(at.error("cannot mutate or move an owner during iteration"));
        }
        Ok(())
    }

    pub(super) fn take_owner(&mut self, owner: Owner, at: Pos) -> Checked<()> {
        self.check_iteration(owner.id, at)?;
        let event = if self.cleaning {
            Event::Finish(owner.id)
        } else {
            Event::Move(owner.id)
        };
        self.push(at, Inst::Life(event));
        Ok(())
    }

    pub(super) fn owner_argument(
        &mut self,
        name: &str,
        arg: &Expr,
        env: &Env,
        expected: Resource,
    ) -> Checked<Owner> {
        let operation = crate::library::lookup(name).unwrap().name;
        let consume = matches!(operation, "release" | "close");
        let n = match (&arg.kind, consume) {
            (ExprKind::Move(n), true) | (ExprKind::Name(n), false) => n,
            (_, true) => return Err(arg.at.error("consuming call requires move owner")),
            _ => return Err(arg.at.error("expected a named owner")),
        };
        let Some(Local::Owner(owner)) = env.get(n) else {
            return Err(arg.at.error("expected a collection or file owner"));
        };
        if owner.kind != expected && !(owner.kind.file() && expected.file()) {
            return Err(arg.at.error(format!(
                "expected {} owner",
                match expected {
                    Resource::Vec(_) => "Vec",
                    Resource::HashMap(..) => "HashMap",
                    Resource::String => "String",
                    _ => "File",
                }
            )));
        }
        if consume {
            self.take_owner(*owner, arg.at)?;
        } else {
            // Default to an exclusive operation. New methods must explicitly
            // opt into sharing to coexist with a live view.
            let shared = (expected == Resource::String && operation == "write_string")
                || matches!(
                    operation,
                    "contains"
                        | "contains_key"
                        | "value_at"
                        | "starts_with"
                        | "get"
                        | "len"
                        | "capacity"
                        | "view"
                        | "byte_at"
                        | "equal"
                        | "key_at"
                );
            if !shared {
                self.check_iteration(owner.id, arg.at)?;
                if expected.file() {
                    if owner.writable != matches!(operation, "write" | "write_string") {
                        return Err(arg.at.error("file mode does not permit this operation"));
                    }
                } else if !owner.writable {
                    return Err(arg.at.error("collection mutation requires var"));
                }
            }
            self.push(
                arg.at,
                Inst::Life(if shared {
                    Event::Read(owner.id)
                } else {
                    Event::Write(owner.id)
                }),
            );
        }
        Ok(*owner)
    }

    // Iterate over a frozen extent. Hash tables scan slots once, skipping
    // empty and deleted entries via the same Option tag as ordinary lookup.
    pub(super) fn iterator(
        &mut self,
        e: &Expr,
        env: &Env,
    ) -> Checked<(Owner, Scalar, &'static str)> {
        if let ExprKind::Call(name, args) = &e.kind {
            let (limit, fetch) = match name.as_str() {
                "__iter_items" => ("__std_vec_len", "__std_vec_get"),
                "__iter_bytes" => ("__std_string_len", "__std_string_byte_at"),
                "__iter_values" => ("__std_map_capacity", "__std_map_value_at"),
                "__iter_keys" => ("__std_map_capacity", "__std_map_key_at"),
                _ => {
                    return Err(e
                        .at
                        .error("expected vec.items, string.bytes, map.keys or map.values"));
                }
            };
            let (end, _) = self.call(e.at, limit, args, env)?;
            let Local::Owner(owner) = env[named(&args[0])?] else {
                unreachable!()
            };
            return Ok((owner, end, fetch));
        }
        Err(e.at.error("expected range or collection iterator"))
    }

    pub(super) fn next_item(
        &mut self,
        at: Pos,
        owner: Owner,
        fetch: &str,
        i: Slot,
        next: usize,
    ) -> Checked<Scalar> {
        self.push(at, Inst::Life(Event::Read(owner.id)));
        let sig = self.signatures[fetch].specialize(at, fetch, owner.kind)?;
        let Type::Option(item) = sig.result.kind else {
            unreachable!()
        };
        let option = self.emit(at, sig.result, |d| {
            Inst::Call(d, fetch.into(), vec![owner.value.slot, i], vec![at, at])
        });
        self.unit.native_calls.insert(option.slot, sig);
        self.push(at, Inst::Jz(option.slot, next));
        Ok(self.emit(at, Range::full(item.ty()), |d| {
            Inst::Payload(d, option.slot, item.ty())
        }))
    }
}
