//! Two independent fixed points over the emitted control-flow graph.
//! Backward liveness ends a loan after its last possible use. Forward
//! typestate tracks each linear binding even after all its reads are over.
use super::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Event {
    Open(usize),
    Read(usize),
    Write(usize),
    Move(usize),
    Lock(usize),
    Finish(usize),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub resource: Option<Resource>,
    pub arena: Option<usize>,
    pub at: Pos,
    pub root: usize,
    pub parent: Option<usize>,
    pub exclusive: bool,
    pub owner: bool,
    pub input: bool,
}

pub(super) fn verify(u: &Unit, at: &[Pos]) -> Checked<()> {
    if u.places.is_empty() {
        return Ok(());
    }
    let n = u.code.len();
    let mut labels = HashMap::new();
    for (i, inst) in u.code.iter().enumerate() {
        if let Inst::Label(l) = inst {
            labels.insert(*l, i);
        }
    }
    let mut preds = vec![Vec::new(); n];
    let mut succ = vec![Vec::new(); n];
    for (i, inst) in u.code.iter().enumerate() {
        if let Inst::Jz(_, label) | Inst::Jump(label) = inst {
            succ[i].push(labels[label]);
        }
        if !matches!(inst, Inst::Jump(_) | Inst::Ret(_)) {
            succ[i].push(i + 1);
        }
        for &dest in &succ[i] {
            preds[dest].push(i);
        }
    }
    loans(u, at, &preds)?;
    owners(u, at, &succ)
}

fn ancestor(u: &Unit, parent: usize, mut child: usize) -> bool {
    while let Some(p) = u.places[child].parent {
        if parent == p {
            return true;
        }
        child = p;
    }
    false
}

fn loans(u: &Unit, at: &[Pos], preds: &[Vec<usize>]) -> Checked<()> {
    use Event::*;
    let mut live = vec![BTreeSet::<usize>::new(); u.code.len()];
    let mut work: VecDeque<_> = (0..u.code.len()).rev().collect();
    while let Some(pc) = work.pop_front() {
        let mut before = live[pc].clone();
        if let Inst::Life(event) = u.code[pc] {
            match event {
                Open(id) => {
                    before.remove(&id);
                }
                Lock(_) => {}
                Read(id) | Write(id) | Move(id) | Finish(id) => {
                    let place = &u.places[id];
                    for &other in &live[pc] {
                        let loan = &u.places[other];
                        if other == id || loan.root != place.root || ancestor(u, other, id) {
                            continue;
                        }
                        if loan.exclusive || !matches!(event, Read(_)) {
                            return Err(at[pc].error(format!(
                                "storage is borrowed by a live loan from line {}",
                                loan.at.line
                            )));
                        }
                    }
                    if place.parent.is_some() {
                        before.insert(id);
                    }
                }
            }
        }
        for &p in &preds[pc] {
            let old = live[p].len();
            live[p].extend(&before);
            if live[p].len() != old {
                work.push_back(p);
            }
        }
    }
    Ok(())
}

fn owners(u: &Unit, at: &[Pos], succ: &[Vec<usize>]) -> Checked<()> {
    use Event::*;
    // Bitwise union retains every possibility at a join. Only a definitely
    // live owner may be consumed. A deferred owner remains usable until exit.
    const DEAD: u8 = 1;
    const LIVE: u8 = 2;
    const LOCKED: u8 = 4;
    let ids: Vec<_> = u
        .places
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.owner.then_some(i))
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let index: HashMap<_, _> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut incoming = vec![Vec::<u8>::new(); u.code.len()];
    incoming[0] = vec![DEAD; ids.len()];
    let mut queue = VecDeque::from([0]);
    let leak = |id: usize| {
        let place = &u.places[id];
        match place.resource {
            Some(Resource::File | Resource::Writer) => place
                .at
                .error("unclosed File: call fs.close(move file) on every exit"),
            Some(kind) => place.at.error(format!(
                "unreleased {kind}: release or defer cleanup on every exit"
            )),
            None => place
                .at
                .error("unreleased Buffer: move, release or defer cleanup on every exit"),
        }
    };
    while let Some(pc) = queue.pop_front() {
        let mut state = incoming[pc].clone();
        // Reset starts a new generation. No path may carry a child owner
        // into it. The loan pass already forbids a child outliving its owner.
        if let Inst::Reset(pool, _) | Inst::Life(Move(pool) | Finish(pool)) = u.code[pc]
            && let Some(&child) = ids
                .iter()
                .find(|&&id| u.places[id].arena == Some(pool) && state[index[&id]] != DEAD)
        {
            return Err(at[pc].error(format!(
                "cannot reset or release arena with a live region owner from line {}",
                u.places[child].at.line
            )));
        }
        if let Inst::Life(event) = u.code[pc] {
            let id = match event {
                Open(x) | Read(x) | Write(x) | Move(x) | Lock(x) | Finish(x) => x,
            };
            if let Some(&i) = index.get(&id) {
                let s = &mut state[i];
                match event {
                    Open(_) => {
                        if *s != DEAD {
                            return Err(leak(id));
                        }
                        *s = LIVE;
                    }
                    _ if *s & DEAD != 0 => {
                        let kind = match u.places[id].resource {
                            Some(Resource::File | Resource::Writer) => {
                                "use after move or close of File"
                            }
                            Some(_) => "use after move or release of collection",
                            None => "use after move or release of Buffer",
                        };
                        return Err(at[pc].error(kind));
                    }
                    Read(_) | Write(_) => {}
                    Finish(_) if *s == LOCKED => *s = DEAD,
                    Lock(_) if *s == LIVE => *s = LOCKED,
                    Move(_) if *s == LIVE => *s = DEAD,
                    _ => {
                        return Err(at[pc].error("owner already reserved for deferred cleanup"));
                    }
                }
            }
        }
        for &next in &succ[pc] {
            let target = &mut incoming[next];
            if target.is_empty() {
                target.clone_from(&state);
                queue.push_back(next);
                continue;
            }
            let mut changed = false;
            for (old, new) in target.iter_mut().zip(&state) {
                changed |= *old | new != *old;
                *old |= new;
            }
            if changed {
                queue.push_back(next);
            }
        }
    }
    // Diagnose leaks after convergence so a path arriving later can
    // identify the actual use-after-move site before its downstream exit.
    for (inst, state) in u.code.iter().zip(incoming) {
        if matches!(inst, Inst::Ret(_))
            && let Some(i) = state.iter().position(|s| *s != DEAD)
        {
            return Err(leak(ids[i]));
        }
    }
    Ok(())
}
