//! Trusted, compiler-supplied signatures. A reserved symbol is reachable
//! only through a checked import. Native functions are leaves in the DAG.
use crate::syntax::{Atom, Effects, Type};

pub struct Function {
    pub module: &'static str,
    pub name: &'static str,
    pub params: &'static [Type],
    pub result: Type,
}
impl Function {
    pub fn symbol(&self) -> String {
        format!("__std_{}_{}", self.module, self.name)
    }
    pub fn qualified(&self) -> String {
        format!("std.{}.{}", self.module, self.name)
    }
    pub fn effects(&self) -> Effects {
        if self.module == "text" {
            Effects::new()
        } else {
            Effects::from(["block".into(), "io".into()])
        }
    }
}
pub const SLICE: &str = "__std_text_slice";
const IO_RESULT: Type = Type::Result(Atom::I32, Atom::IoError);
const DEST: Type = Type::View(Atom::I32, true);
const SOURCE: Type = Type::View(Atom::I32, false);
use Type::{I32, Str};
pub const FUNCTIONS: &[Function] = &[
    Function {
        module: "text",
        name: "equal",
        params: &[Str, Str],
        result: Type::Bool,
    },
    Function {
        module: "text",
        name: "byte_at",
        params: &[Str, I32],
        result: Type::Option(Atom::I32),
    },
    // Only match and try may consume the private fallible descriptor.
    Function {
        module: "text",
        name: "slice",
        params: &[Str, I32, I32],
        result: Str,
    },
    Function {
        module: "io",
        name: "write",
        params: &[Str],
        result: IO_RESULT,
    },
    Function {
        module: "io",
        name: "write_i32",
        params: &[I32],
        result: IO_RESULT,
    },
    Function {
        module: "io",
        name: "write_bytes",
        params: &[SOURCE, I32],
        result: IO_RESULT,
    },
    Function {
        module: "io",
        name: "read",
        params: &[DEST],
        result: IO_RESULT,
    },
    Function {
        module: "fs",
        name: "read",
        params: &[Str, DEST],
        result: IO_RESULT,
    },
    Function {
        module: "fs",
        name: "write_new",
        params: &[Str, Str],
        result: IO_RESULT,
    },
];
pub fn lookup(symbol: &str) -> Option<&'static Function> {
    if !symbol.starts_with("__std_") {
        return None;
    }
    FUNCTIONS.iter().find(|f| f.symbol() == symbol)
}
