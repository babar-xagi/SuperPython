//! Native words never become ordinary scalars. A successful constructor
//! creates one place. Moving that place transfers its rights without copying
//! the underlying buffer or file descriptor.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Owner {
    pub id: usize,
    pub value: Scalar,
    pub kind: Resource,
    // Collection writes need var. File rights come from the open operation.
    writable: bool,
}

impl Owner {
    pub(super) fn method(self, method: &str) -> String {
        let module = match self.kind {
            Resource::Vec => "vec",
            Resource::String => "string",
            Resource::HashMap => "map",
            Resource::File => "fs",
        };
        format!("__std_{module}_{method}")
    }
}

impl Lower<'_> {
    fn resource_place(&mut self, at: Pos, kind: Resource) -> usize {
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
                if let Some(call) = self.fallible(inner)
                    && call.kind != Type::Str =>
            {
                let Local::Owner(o) = self.try_native(e.at, call, env)? else {
                    unreachable!()
                };
                o
            }
            ExprKind::Move(n) if let Some(Local::Owner(old)) = env.get(n) => {
                self.take_owner(*old, e.at)?;
                Owner {
                    id: self.resource_place(e.at, old.kind),
                    ..*old
                }
            }
            ExprKind::Name(n) if matches!(env.get(n), Some(Local::Owner(_))) => {
                return Err(e.at.error("linear owner requires move"));
            }
            _ => return Ok(None),
        };
        if ty.is_some_and(|t| t != Annotation::Scalar(Type::Handle(owner.kind))) {
            return Err(e.at.error("owner type does not match binding"));
        }
        if owner.kind != Resource::File {
            owner.writable = mutable;
        }
        Ok(Some(Local::Owner(owner)))
    }

    pub(super) fn open_native(&mut self, at: Pos, value: Scalar, symbol: &str) -> Local {
        if let Type::Handle(kind) = value.declared.kind {
            Local::Owner(Owner {
                id: self.resource_place(at, kind),
                value,
                kind,
                writable: symbol == "__std_fs_create_new",
            })
        } else {
            Local::Scalar(value)
        }
    }

    pub(super) fn check_iteration(&self, id: usize, at: Pos) -> Checked<()> {
        if self.iterating.contains(&id) && !self.cleaning {
            return Err(at.error("cannot mutate or move an owner during iteration"));
        }
        Ok(())
    }

    fn take_owner(&mut self, owner: Owner, at: Pos) -> Checked<()> {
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
        if owner.kind != expected {
            return Err(arg.at.error(format!("expected {expected:?} owner")));
        }
        if consume {
            self.take_owner(*owner, arg.at)?;
        } else {
            // Default to an exclusive operation. New methods must explicitly
            // opt into sharing to coexist with a live view.
            let shared = (expected == Resource::String && operation == "write_string")
                || matches!(
                    operation,
                    "get" | "len" | "capacity" | "view" | "byte_at" | "equal" | "key_at"
                );
            if !shared {
                self.check_iteration(owner.id, arg.at)?;
                if expected == Resource::File {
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
                "__iter_keys" => ("__std_map_capacity", "__std_map_key_at"),
                _ => return Err(e.at.error("expected vec.items, string.bytes or map.keys")),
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
    ) -> Scalar {
        self.push(at, Inst::Life(Event::Read(owner.id)));
        let option = self.emit(at, Range::full(Type::Option(Atom::I32)), |d| {
            Inst::Call(d, fetch.into(), vec![owner.value.slot, i], vec![at, at])
        });
        self.push(at, Inst::Jz(option.slot, next));
        self.emit(at, Range::full(Type::I32), |d| {
            Inst::Payload(d, option.slot, Type::I32)
        })
    }
}
