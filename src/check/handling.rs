//! Result obligations are structural. Even a known success needs an
//! explicit handler. Join with union so handling on one branch cannot
//! discharge an obligation on its sibling.
use super::*;
use std::collections::{BTreeSet, VecDeque};

pub(super) fn verify(unit: &Unit, positions: &[Pos]) -> Checked<()> {
    use Inst::*;
    let result = |slot: &Slot| matches!(unit.tagged.get(slot), Some(Type::Result(..)));
    if !unit.tagged.keys().any(result) {
        return Ok(());
    }
    let mut labels = HashMap::new();
    let mut origins = HashMap::new();
    for (pc, inst) in unit.code.iter().enumerate() {
        if let Label(id) = inst {
            labels.insert(*id, pc);
        }
        if let Arg(d, _)
        | Copy(d, _)
        | Pack(d, ..)
        | CheckedMath(d, ..)
        | RegionStorage(d, ..)
        | Call(d, ..) = inst
            && result(d)
        {
            origins.insert(*d, positions[pc]);
        }
    }
    let mut incoming = vec![None::<BTreeSet<Slot>>; unit.code.len()];
    let mut queue = VecDeque::from([0]);
    incoming[0] = Some(BTreeSet::new());
    while let Some(pc) = queue.pop_front() {
        let mut pending = incoming[pc].clone().unwrap();
        let inst = &unit.code[pc];
        // Passing a Result transfers the obligation to its parameter. A
        // binding gets a fresh identity even for an immutable scalar copy.
        match inst {
            Jz(v, _) | Ret(v) | Copy(_, v) | Set(_, v) => {
                pending.remove(v);
            }
            Call(_, _, args, _) => {
                for v in args {
                    pending.remove(v);
                }
            }
            _ => {}
        }
        let ignored = |slot: &Slot| {
            origins[slot].error("unhandled Result: match, propagate with try, pass or return it")
        };
        if let Arg(d, _)
        | Copy(d, _)
        | Set(d, _)
        | Pack(d, ..)
        | CheckedMath(d, ..)
        | RegionStorage(d, ..)
        | Call(d, ..) = inst
            && result(d)
            && !pending.insert(*d)
        {
            return Err(ignored(d));
        }
        let mut visit = |dest: usize| {
            let first = incoming[dest].is_none();
            let state = incoming[dest].get_or_insert_with(BTreeSet::new);
            let before = state.len();
            state.extend(&pending);
            if first || before != state.len() {
                queue.push_back(dest);
            }
        };
        match inst {
            Ret(_) => {
                if let Some(slot) = pending.first() {
                    return Err(ignored(slot));
                }
            }
            Jump(id) => visit(labels[id]),
            Jz(_, id) => {
                visit(labels[id]);
                visit(pc + 1);
            }
            _ => visit(pc + 1),
        }
    }
    Ok(())
}
