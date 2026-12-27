//! Local regions own a system buffer or borrow an inline array. A placement policy
//! chooses an element offset but never receives the backing pointer.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Pool {
    pub owner: Sequence,
    pub cursor: Slot,
    pub loan: Option<usize>,
    creation: usize,
}

impl Lower<'_> {
    pub(super) fn create_arena(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
    ) -> Checked<Local> {
        let (backing, policy) = match (name, args) {
            ("arena", [b]) => (b, None),
            ("custom_allocator", [b, p]) => {
                let ExprKind::Name(n) = &p.kind else {
                    return Err(p.at.error("expected placement function name"));
                };
                let sig = self
                    .signatures
                    .get(n)
                    .filter(|_| !env.contains_key(n))
                    .ok_or_else(|| p.at.error("unknown allocator policy"))?;
                if sig.params.len() != 3
                    || sig.result.kind != Type::I32
                    || sig
                        .params
                        .iter()
                        .any(|(_, r)| r.kind != Type::I32 || *r != Range::full(Type::I32))
                {
                    return Err(p.at.error(
                        "placement requires three unrestricted i32 inputs and an i32 result",
                    ));
                }
                (b, Some(n.clone()))
            }
            _ => {
                return Err(at.error(
                    "expected arena(move backing) or custom_allocator(move backing, placement)",
                ));
            }
        };
        let (owner, loan) = match &backing.kind {
            ExprKind::Move(n) => {
                let mut owner = sequence(env, n, false, backing.at)?;
                if self.unit.regions.contains_key(&owner.region.base) {
                    return Err(at.error("region buffer cannot back another arena"));
                }
                self.consume(owner, at)?;
                owner.id = self.place(at, None, false, true, false);
                (owner, None)
            }
            ExprKind::Call(n, _) if n == "edit" => {
                let backing = self.memory_expr(backing, env)?;
                if backing.elem != Type::I32 || backing.region.indirect {
                    return Err(at.error("arena requires an edit of an inline i32 array"));
                }
                // Keep the loan live through arena release. Forget all facts
                // about the array contents before indirect writes are possible.
                let desc = self.emit(at, Range::full(Type::Buffer), |d| {
                    Inst::Describe(d, backing.region)
                });
                self.push(at, Inst::Forget(backing.region));
                (self.external(at, desc, false, None)?, Some(backing.id))
            }
            _ => {
                return Err(backing
                    .at
                    .error("arena requires move of a Buffer or edit of an inline array"));
            }
        };
        let cursor = self.reserve(1);
        let creation = self.unit.code.len();
        self.push(
            at,
            Inst::Arena {
                borrowed: loan.is_some(),
                id: owner.id,
                base: owner.region.base,
                cursor,
                policy,
            },
        );
        Ok(Local::Arena(Pool {
            loan,
            owner,
            cursor,
            creation,
        }))
    }

    fn pool(&self, at: Pos, args: &[Expr], env: &Env) -> Checked<Pool> {
        if let [
            Expr {
                kind: ExprKind::Name(n),
                ..
            },
        ] = args
            && let Some(Local::Arena(pool)) = env.get(n)
        {
            return Ok(*pool);
        }
        Err(at.error("expected one named Arena"))
    }

    pub(super) fn inspect_arena(
        &mut self,
        at: Pos,
        name: &str,
        args: &[Expr],
        env: &Env,
    ) -> Checked<Scalar> {
        let pool = self.pool(at, args, env)?;
        self.access(pool.owner, false, at);
        let src = if name == "arena_used" {
            pool.cursor
        } else {
            pool.owner.region.len
        };
        Ok(self.emit(at, Range::full(Type::I32), |d| Inst::Copy(d, src)))
    }

    pub(super) fn reset(&mut self, at: Pos, args: &[Expr], env: &Env) -> Checked<()> {
        let pool = self.pool(at, args, env)?;
        self.access(pool.owner, true, at);
        self.push(at, Inst::Reset(pool.owner.id, pool.cursor));
        Ok(())
    }

    pub(super) fn bump(&mut self, at: Pos, pool: Pool, count: Slot) -> Scalar {
        self.access(pool.owner, true, at);
        let Inst::Arena { policy, .. } = &self.unit.code[pool.creation] else {
            unreachable!()
        };
        let start = if let Some(name) = policy.clone() {
            let args = vec![pool.cursor, pool.owner.region.len, count];
            self.emit(at, Range::full(Type::I32), |d| {
                Inst::Call(d, name, args, vec![at; 3])
            })
            .slot
        } else {
            pool.cursor
        };
        let v = self.emit(at, Range::full(Type::Buffer), |dst| Inst::Bump {
            dst,
            base: pool.owner.region.base,
            cursor: pool.cursor,
            start,
            count,
        });
        self.reserve(1);
        self.unit.regions.insert(v.slot, pool.owner.id);
        v
    }
}

impl Lower<'_> {
    /// Reuse the same checked bump and pure placement policy as Buffer.
    /// Only the initialized data lives in the region. The header is a
    /// function-local value with the same lifetime as this owner.
    pub(super) fn collection_storage(
        &mut self,
        at: Pos,
        kind: Resource,
        pool: Pool,
        cap: &Expr,
        env: &Env,
        old: Option<Slot>,
    ) -> Checked<Scalar> {
        let layout = match kind {
            Resource::Vec(_) => 0,
            Resource::String => 1,
            Resource::HashMap(..) => 2,
            _ => return Err(at.error("file handles cannot use region storage")),
        };
        let cap = self.integer(cap, env)?;
        let count = self.emit(at, Range::full(Type::I32), |d| {
            Inst::StorageWords(d, layout, cap, old)
        });
        let mem = self.bump(at, pool, count.slot);
        let result = if old.is_some() {
            Type::Result(Atom::I32, Atom::AllocError)
        } else {
            Type::Handle(kind)
        };
        let value = self.emit(at, Range::full(result), |d| {
            Inst::RegionStorage(d, layout, cap, mem.slot, old, result)
        });
        if old.is_none() {
            // Six header cells and one alignment cell for x86-64.
            self.reserve(7);
            self.pool_origins.insert(value.slot, pool);
        }
        Ok(value)
    }
}
