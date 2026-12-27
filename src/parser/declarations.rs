//! Collect module names first so constructors and calls work before the
//! declaration. Replay each generic declaration for the finite Copy domain.
use super::*;

struct Declaration {
    display: String,
    start: usize,
    name: String,
    public: bool,
    kind: String,
    params: Vec<String>,
}

impl Parser<'_> {
    pub(super) fn declarations(
        &mut self,
        module: &str,
        functions: &mut Vec<Function>,
    ) -> Checked<HashMap<String, String>> {
        let mut exports = HashMap::new();
        let mut decls = Vec::new();
        while self.current().text != END {
            let at = self.current().at;
            let public = self.take("pub");
            let kind = self.current().text;
            if !matches!(kind, "struct" | "enum" | "def") {
                return Err(at.error("expected a declaration, imports must precede definitions"));
            }
            self.index += 1;
            let local = self.binding_name()?;
            if builtin(&local) {
                return Err(at.error("reserved builtin function name"));
            }
            // Encoding each component length prevents collisions between
            // a.b_c and a_b.c and is independent of import traversal order.
            let (name, display) = if module.is_empty() {
                (local.clone(), local.clone())
            } else {
                let prefix = module
                    .split('.')
                    .map(|s| format!("{}_{s}", s.len()))
                    .collect::<String>();
                (format!("__m{prefix}_{local}"), format!("{module}.{local}"))
            };
            if self.scope.insert(local.clone(), name.clone()).is_some()
                || self.modules.contains(&local)
            {
                return Err(at.error(format!("duplicate definition or import {local}")));
            }
            if public {
                exports.insert(local, name.clone());
            }
            let mut params = Vec::new();
            if self.take("[") {
                loop {
                    let param = self.binding_name()?;
                    if params.contains(&param) || params.len() >= 2 {
                        return Err(at.error("expected one or two distinct type parameters"));
                    }
                    if self.take(":") && !self.take("Copy") {
                        return Err(at.error("only the Copy bound is supported"));
                    }
                    params.push(param);
                    if !self.take(",") {
                        break;
                    }
                }
                self.expect("]")?;
                if name == "main" {
                    return Err(at.error("main cannot be generic"));
                }
            }
            let start = self.index;
            // Skip only the indented suite. Its grammar is parsed below,
            // including contracts and all bodies even for unused definitions.
            while !matches!(self.current().text, NL | END) {
                self.index += 1;
            }
            self.expect(NL)?;
            self.expect(INDENT)?;
            let mut depth = 1;
            while depth != 0 {
                match self.current().text {
                    END => return Err(at.error("unterminated declaration")),
                    INDENT => depth += 1,
                    DEDENT => depth -= 1,
                    _ => {}
                }
                self.index += 1;
            }
            decls.push((
                at,
                Declaration {
                    display,
                    start,
                    name,
                    public,
                    kind: kind.into(),
                    params,
                },
            ));
        }
        // Reserve every concrete type ID before resolving forward field
        // references. Constructors are registered in exactly this order.
        decls.sort_by_key(|(_, d)| d.kind == "def");
        let first = self.catalog.layouts.len();
        let mut next = first;
        for (_, d) in decls.iter().filter(|(_, d)| d.kind != "def") {
            for bits in 0..(1 << d.params.len()) {
                let args = (0..d.params.len())
                    .map(|i| if bits & (1 << i) == 0 { "i32" } else { "bool" })
                    .collect::<Vec<_>>();
                let key = if args.is_empty() {
                    d.name.clone()
                } else {
                    format!("{}[{}]", d.name, args.join(","))
                };
                self.catalog.types.insert(key, next);
                next += 1;
            }
        }
        for (at, d) in decls {
            self.scalar_payload = false;
            let mut owner_generic = false;
            for bits in 0..(1 << d.params.len()) {
                self.index = d.start;
                self.params.clear();
                let mut args = Vec::new();
                for (i, p) in d.params.iter().enumerate() {
                    let atom = if bits & (1 << i) == 0 {
                        Atom::I32
                    } else {
                        Atom::Bool
                    };
                    self.params.insert(p.clone(), atom);
                    args.push(if atom == Atom::I32 { "i32" } else { "bool" });
                }
                if d.kind == "def" {
                    let symbol = if args.is_empty() {
                        d.name.clone()
                    } else {
                        format!("__g{}_{}", args.join("_"), d.name)
                    };
                    let label = if args.is_empty() {
                        d.display.clone()
                    } else {
                        format!("{}[{}]", d.display, args.join(","))
                    };
                    self.catalog.names.insert(symbol.clone(), label);
                    let f = self.function(at, d.public, symbol.clone())?;
                    if !args.is_empty() {
                        owner_generic |=
                            f.params.iter().map(|(_, t)| *t).chain([f.result]).any(|t| {
                                matches!(t, Type::Handle(Resource::Vec(_) | Resource::HashMap(..)))
                            });
                        if f.failure.is_some() {
                            return Err(at.error("owner factories require concrete signatures"));
                        }
                        let transferable = |t| copy_value(t) || matches!(t, Type::Handle(_));
                        if f.params.iter().any(|(_, t)| !transferable(*t))
                            || !(transferable(f.result)
                                || (owner_generic && f.result == Type::Unit))
                        {
                            return Err(at.error(
                                "generic functions require copyable values, collection owners or tagged results",
                            ));
                        }
                        self.catalog
                            .generics
                            .entry(d.name.clone())
                            .or_default()
                            .push(symbol);
                    }
                    functions.push(f);
                } else {
                    let id = self.catalog.layouts.len();
                    let variants = d.kind == "enum";
                    self.suite()?;
                    let mut members = Vec::new();
                    while !self.take(DEDENT) {
                        let pos = self.current().at;
                        let field = self.binding_name()?;
                        if members.iter().any(|(n, _)| n == &field) {
                            return Err(pos.error("duplicate field or variant"));
                        }
                        let ty = if variants {
                            if self.take("(") {
                                let t = self.ty()?;
                                if t == Type::Buffer {
                                    return Err(pos.error("enum payload cannot own storage"));
                                }
                                self.expect(")")?;
                                Some(t)
                            } else {
                                None
                            }
                        } else {
                            if members.len() == 4 {
                                return Err(pos.error("struct exceeds four inline fields"));
                            }
                            self.expect(":")?;
                            if self.current().text == "Buffer" {
                                if !d.params.is_empty() {
                                    return Err(pos.error("owning structs cannot be generic"));
                                }
                                Some(self.ty()?)
                            } else {
                                Some(self.ty()?)
                            }
                        };
                        members.push((field, ty));
                        self.expect(NL)?;
                    }
                    self.catalog
                        .constructors
                        .entry(d.name.clone())
                        .or_default()
                        .push(id);
                    self.catalog.layouts.push(Layout {
                        at,
                        width: 0,
                        base: d.name.clone(),
                        name: if args.is_empty() {
                            d.display.clone()
                        } else {
                            format!("{}[{}]", d.display, args.join(","))
                        },
                        public: d.public,
                        variants,
                        members,
                    });
                }
            }
            if owner_generic && self.scalar_payload {
                self.collection_variants(at, &d, functions);
            }
            // Only plain, single-parameter functions support the additional
            // scalar ABI. These candidate bodies enter lowering on first use.
            if d.kind == "def" && d.params.len() == 1 && !self.scalar_payload {
                self.catalog.extended.insert(d.name.clone());
                for ty in [
                    "i8", "i16", "i64", "u8", "u16", "u32", "u64", "isize", "usize", "f32", "f64",
                    "str",
                ] {
                    self.index = d.start;
                    self.extra = Some(Number::named(ty).map(Type::Number).unwrap_or(Type::Str));
                    let symbol = format!("__g{ty}_{}", d.name);
                    let f = self.function(at, d.public, symbol.clone())?;
                    self.catalog
                        .names
                        .insert(symbol.clone(), format!("{}[{ty}]", d.display));
                    self.catalog.generics.get_mut(&d.name).unwrap().push(symbol);
                    functions.push(f);
                }
                self.extra = None;
            }
        }
        layout::resolve(&mut self.catalog, first)?;
        Ok(exports)
    }

    // Base i32/bool variants have already passed parsing. Add candidates
    // from the finite cell domain, checking their bodies only if called.
    // A parameter also used in a narrower layout may rule out a candidate.
    fn collection_variants(&mut self, at: Pos, d: &Declaration, functions: &mut Vec<Function>) {
        let domain = ["i32", "bool", "i8", "u8", "i16", "u16", "u32"];
        let end = self.index;
        for index in 0..domain.len().pow(d.params.len() as u32) {
            let mut n = index;
            let mut args = Vec::new();
            for p in &d.params {
                let ty = domain[n % domain.len()];
                n /= domain.len();
                let atom =
                    Atom::named(ty).unwrap_or_else(|| Atom::Integer(Number::named(ty).unwrap()));
                self.params.insert(p.clone(), atom);
                args.push(ty);
            }
            if args.iter().all(|t| matches!(*t, "i32" | "bool")) {
                continue;
            }
            self.index = d.start;
            let symbol = format!("__g{}_{}", args.join("_"), d.name);
            if let Ok(mut f) = self.function(at, d.public, symbol.clone()) {
                f.on_demand = true;
                self.catalog
                    .names
                    .insert(symbol.clone(), format!("{}[{}]", d.display, args.join(",")));
                self.catalog.generics.get_mut(&d.name).unwrap().push(symbol);
                functions.push(f);
            }
        }
        self.index = end;
    }

    pub(super) fn qualified(&mut self) -> Checked<String> {
        let at = self.current().at;
        let mut name = self.name()?;
        if self.modules.contains(&name) {
            self.expect(".")?;
            name.push('.');
            name.push_str(&self.name()?);
            if !self.scope.contains_key(&name) {
                return Err(at.error(format!("missing or private module member {name}")));
            }
        }
        Ok(name)
    }

    pub(super) fn data_type(&mut self) -> Checked<Type> {
        let at = self.current().at;
        let path = self.qualified()?;
        let mut key = self
            .scope
            .get(&path)
            .cloned()
            .ok_or_else(|| at.error(format!("unknown type {path}")))?;
        if self.take("[") {
            let mut args = Vec::new();
            loop {
                args.push(if self.atom(false)? == Atom::I32 {
                    "i32"
                } else {
                    "bool"
                });
                if !self.take(",") {
                    break;
                }
            }
            self.expect("]")?;
            key = format!("{key}[{}]", args.join(","));
        }
        self.catalog
            .types
            .get(&key)
            .copied()
            .map(Type::Data)
            .ok_or_else(|| {
                at.error(format!(
                    "unknown type or incorrect type arguments for {path}"
                ))
            })
    }
}
fn copy_value(t: Type) -> bool {
    matches!(
        t,
        Type::I32
            | Type::Bool
            | Type::Data(_)
            | Type::Option(_)
            | Type::Result(..)
            | Type::Str
            | Type::Number(_)
    )
}
