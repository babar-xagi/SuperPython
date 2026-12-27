//! Trusted, compiler-supplied signatures. A reserved symbol is reachable
//! only through a checked import. Native functions are leaves in the DAG.
use crate::syntax::{Atom, Effects, Resource, Type};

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
        match (self.module, self.name) {
            ("fs" | "io", _) => Effects::from(["block".into(), "io".into()]),
            (_, "new") => Effects::from(["alloc".into()]),
            (_, "reserve") => Effects::from(["alloc".into(), "free".into()]),
            (_, "release") => Effects::from(["free".into()]),
            _ => Effects::new(),
        }
    }
}
pub const SLICE: &str = "__std_text_slice";
const IO_RESULT: Type = Type::Result(Atom::I32, Atom::IoError);
const DEST: Type = Type::View(Atom::I32, true);
const SOURCE: Type = Type::View(Atom::I32, false);
use Type::{I32, Str};
const VEC: Type = Type::Handle(Resource::Vec(Atom::I32));
const STRING: Type = Type::Handle(Resource::String);
const MAP: Type = Type::Handle(Resource::HashMap(Atom::I32, Atom::I32));
const FILE: Type = Type::Handle(Resource::File);
const BOUNDED: Type = Type::Result(Atom::I32, Atom::Bounds);
const GROW: Type = Type::Result(Atom::I32, Atom::AllocError);
const ITEM: Type = Type::Option(Atom::I32);

// Iterator adapters expand into checked loops and have no external ABI.
pub const ITERATORS: &[(&str, &str, &str)] = &[
    ("vec", "items", "__iter_items"),
    ("map", "keys", "__iter_keys"),
    ("map", "values", "__iter_values"),
    ("string", "bytes", "__iter_bytes"),
];

const fn native(
    module: &'static str,
    name: &'static str,
    params: &'static [Type],
    result: Type,
) -> Function {
    Function {
        module,
        name,
        params,
        result,
    }
}
pub const FUNCTIONS: &[Function] = &[
    native("vec", "new", &[Type::Allocator, I32], VEC),
    native("vec", "contains", &[VEC, I32], Type::Bool),
    native("vec", "clear", &[VEC], Type::Unit),
    native("vec", "reverse", &[VEC], Type::Unit),
    native("vec", "remove", &[VEC, I32], ITEM),
    native("vec", "len", &[VEC], I32),
    native("vec", "capacity", &[VEC], I32),
    native("vec", "reserve", &[VEC, I32], GROW),
    native("vec", "push", &[VEC, I32], BOUNDED),
    native("vec", "get", &[VEC, I32], ITEM),
    native("vec", "set", &[VEC, I32, I32], BOUNDED),
    native("vec", "pop", &[VEC], ITEM),
    native("vec", "view", &[VEC], SOURCE),
    native("vec", "release", &[VEC], Type::Unit),
    native("string", "new", &[Type::Allocator, I32], STRING),
    native("string", "clear", &[STRING], Type::Unit),
    native("string", "starts_with", &[STRING, Str], Type::Bool),
    native("string", "len", &[STRING], I32),
    native("string", "capacity", &[STRING], I32),
    native("string", "reserve", &[STRING, I32], GROW),
    native("string", "append", &[STRING, Str], BOUNDED),
    native("string", "byte_at", &[STRING, I32], ITEM),
    native("string", "equal", &[STRING, Str], Type::Bool),
    native("string", "release", &[STRING], Type::Unit),
    native("map", "new", &[Type::Allocator, I32], MAP),
    native("map", "contains_key", &[MAP, I32], Type::Bool),
    native("map", "value_at", &[MAP, I32], ITEM),
    native("map", "clear", &[MAP], Type::Unit),
    native("map", "len", &[MAP], I32),
    native("map", "capacity", &[MAP], I32),
    native("map", "reserve", &[MAP, I32], GROW),
    native("map", "put", &[MAP, I32, I32], BOUNDED),
    native("map", "get", &[MAP, I32], ITEM),
    native("map", "remove", &[MAP, I32], ITEM),
    native("map", "key_at", &[MAP, I32], ITEM),
    native("map", "release", &[MAP], Type::Unit),
    native("io", "write_string", &[STRING], IO_RESULT),
    native("fs", "write_string", &[FILE, STRING], IO_RESULT),
    native("fs", "open_read", &[Str], FILE),
    native("fs", "create_new", &[Str], Type::Handle(Resource::Writer)),
    native("fs", "read_into", &[FILE, DEST], IO_RESULT),
    native("fs", "write", &[FILE, Str], IO_RESULT),
    native("fs", "close", &[FILE], IO_RESULT),
    native("text", "equal", &[Str, Str], Type::Bool),
    native("text", "byte_at", &[Str, I32], ITEM),
    // Only match and try may consume the private fallible descriptor.
    native("text", "slice", &[Str, I32, I32], Str),
    native("io", "write", &[Str], IO_RESULT),
    native("io", "write_i32", &[I32], IO_RESULT),
    native("io", "write_bytes", &[SOURCE, I32], IO_RESULT),
    native("io", "read", &[DEST], IO_RESULT),
    native("fs", "read", &[Str, DEST], IO_RESULT),
    native("fs", "write_new", &[Str, Str], IO_RESULT),
];
pub fn lookup(symbol: &str) -> Option<&'static Function> {
    let (module, name) = symbol.strip_prefix("__std_")?.split_once('_')?;
    FUNCTIONS
        .iter()
        .find(|f| f.module == module && f.name == name)
}
