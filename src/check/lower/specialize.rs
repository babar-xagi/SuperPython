//! The native collection ABI stores one 32-bit word per component.
//! Specialize the checked signature, while sharing one runtime per operation.
use super::*;

impl Signature {
    pub(super) fn specialize(&self, at: Pos, name: &str, kind: Resource) -> Checked<Self> {
        let f = crate::library::lookup(name).expect("standard call");
        if kind.module() != f.module {
            return Ok(self.clone());
        }
        let mut sig = self.clone();
        if f.name == "new" {
            sig.result = Range::full(Type::Handle(kind));
            return Ok(sig);
        }
        if !matches!(sig.params.first(),Some((_,r)) if matches!(r.kind,Type::Handle(_))) {
            return Ok(sig);
        }
        sig.params[0].1 = Range::full(Type::Handle(kind));
        match kind {
            Resource::Vec(t) => match f.name {
                "push" | "contains" => sig.params[1].1 = Range::full(t.ty()),
                "set" => {
                    sig.params[2].1 = Range::full(t.ty());
                    sig.result = Range::full(Type::Result(t, Atom::Bounds));
                }
                "get" | "remove" | "pop" => sig.result = Range::full(Type::Option(t)),
                "view" => {
                    if matches!(t, Atom::Integer(_)) {
                        return Err(at.error("vec.view currently requires Vec[i32] or Vec[bool]"));
                    }
                    sig.result = Range::full(Type::View(t, false));
                }
                _ => {}
            },
            Resource::HashMap(k, v) => {
                if matches!(f.name, "get" | "put" | "remove" | "contains_key") {
                    sig.params[1].1 = Range::full(k.ty());
                }
                match f.name {
                    "put" => sig.params[2].1 = Range::full(v.ty()),
                    "key_at" => sig.result = Range::full(Type::Option(k)),
                    "value_at" | "get" | "remove" => sig.result = Range::full(Type::Option(v)),
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(sig)
    }
}
