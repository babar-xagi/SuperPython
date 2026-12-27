//! Recursive descent for suites, precedence climbing for expressions.
use crate::lexer::{DEDENT, END, INDENT, NL, Token, lex};
use crate::syntax::*;

mod declarations;
mod layout;
mod literals;
use crate::numeric::Number;
mod project;
pub use project::Project;
use std::collections::{HashMap, HashSet};

fn builtin(name: &str) -> bool {
    matches!(
        name,
        "ok" | "err"
            | "some"
            | "none"
            | "get"
            | "buffer_zeroed"
            | "system_allocator"
            | "arena"
            | "custom_allocator"
            | "reset"
            | "arena_used"
            | "arena_capacity"
            | "release"
            | "ref"
            | "mutref"
            | "read"
            | "write"
    ) || Math::named(name).is_some()
}

struct Parser<'s> {
    tokens: Vec<Token<'s>>,
    index: usize,
    scope: HashMap<String, String>,
    modules: HashSet<String>,
    params: HashMap<String, Atom>,
    // A T inside Option[T], view[T] or a data layout needs a scalar
    // payload. A bare T can additionally travel as a wide ABI value.
    scalar_payload: bool,
    extra: Option<Type>,
    catalog: Catalog,
}

impl<'s> Parser<'s> {
    fn current(&self) -> Token<'s> {
        self.tokens[self.index]
    }
    fn take(&mut self, text: &str) -> bool {
        if self.current().text == text {
            self.index += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Checked<()> {
        if self.take(text) {
            Ok(())
        } else {
            let token = self.current();
            Err(token
                .at
                .error(format!("expected '{text}', found '{}'", token.text)))
        }
    }
    fn name(&mut self) -> Checked<String> {
        let tok = self.current();
        let name = tok.text;
        if !matches!(name.as_bytes()[0], b'a'..=b'z' | b'A'..=b'Z' | b'_')
            || matches!(
                name,
                "def"
                    | "if"
                    | "else"
                    | "return"
                    | "True"
                    | "False"
                    | "requires"
                    | "ensures"
                    | "bool"
                    | "i32"
                    | "and"
                    | "or"
                    | "not"
                    | "import"
                    | "class"
                    | "async"
                    | "await"
                    | "lambda"
                    | "nonlocal"
                    | "global"
                    | "del"
                    | "assert"
                    | "is"
                    | "with"
                    | "yield"
                    | "finally"
                    | "raise"
                    | "except"
                    | "for"
                    | "in"
                    | "while"
                    | "elif"
                    | "None"
                    | "pass"
                    | "try"
                    | "break"
                    | "continue"
                    | "as"
                    | "from"
                    | "match"
                    | "case"
                    | "let"
                    | "var"
                    | "move"
                    | "pub"
                    | "unsafe"
                    | "extern"
                    | "const"
                    | "struct"
                    | "enum"
                    | "kernel"
                    | "defer"
                    | "_"
            )
            || name.starts_with("__")
        {
            return Err(tok.at.error("expected an identifier"));
        }
        self.index += 1;
        Ok(name.into())
    }
    fn binding_name(&mut self) -> Checked<String> {
        if matches!(
            self.current().text,
            "result"
                | "len"
                | "slice"
                | "view"
                | "edit"
                | "Array"
                | "Buffer"
                | "Allocator"
                | "Arena"
                | "Vec"
                | "HashMap"
                | "String"
                | "File"
                | "Reader"
                | "Writer"
                | "unit"
                | "Result"
                | "Option"
        ) || self.current().text == "str"
            || Number::named(self.current().text).is_some()
            || Atom::named(self.current().text).is_some()
        {
            return Err(self
                .current()
                .at
                .error(format!("reserved name: {}", self.current().text)));
        }
        self.name()
    }
    fn local_name(&mut self) -> Checked<String> {
        let at = self.current().at;
        let name = self.binding_name()?;
        if self.scope.contains_key(&name)
            || self.modules.contains(&name)
            || self.params.contains_key(&name)
        {
            return Err(at.error(format!("local shadows visible declaration {name}")));
        }
        Ok(name)
    }
    fn atom(&mut self, allow_error: bool) -> Checked<Atom> {
        let t = self.current();
        self.scalar_payload |= self.params.contains_key(t.text);
        let a = self
            .params
            .get(t.text)
            .copied()
            .or_else(|| Atom::named(t.text))
            .filter(|a| allow_error || matches!(a, Atom::I32 | Atom::Bool))
            .ok_or_else(|| {
                t.at.error(if allow_error {
                    "expected error type"
                } else {
                    "expected i32 or bool payload"
                })
            })?;
        self.index += 1;
        Ok(a)
    }
    // Collections and scalar success tags share one 32-bit cell ABI.
    // Arrays and views still have their own narrower element domain.
    fn cell(&mut self) -> Checked<Atom> {
        if let Some(&t) = self.params.get(self.current().text) {
            self.index += 1;
            self.scalar_payload = true;
            return Ok(t);
        }
        if let Some(n) = Number::named(self.current().text) {
            if !n.fits_cell() {
                return Err(self
                    .current()
                    .at
                    .error("collection or tagged payload must fit a 32-bit integer cell"));
            }
            self.index += 1;
            return Ok(Atom::Integer(n));
        }
        self.atom(false)
    }
    fn collection(&mut self, map: bool) -> Checked<Resource> {
        self.expect("[")?;
        let first = self.cell()?;
        let kind = if map {
            self.expect(",")?;
            Resource::HashMap(first, self.cell()?)
        } else {
            Resource::Vec(first)
        };
        self.expect("]")?;
        Ok(kind)
    }
    fn ty(&mut self) -> Checked<Type> {
        let map = self.take("HashMap");
        if map || self.take("Vec") {
            return self.collection(map).map(Type::Handle);
        }
        if self.take("String") {
            return Ok(Type::Handle(Resource::String));
        }
        if self.take("Reader") {
            return Ok(Type::Handle(Resource::File));
        }
        if self.take("Writer") {
            return Ok(Type::Handle(Resource::Writer));
        }

        if let Some(atom) = self.params.get(self.current().text) {
            self.index += 1;
            return Ok(self.extra.unwrap_or_else(|| atom.ty()));
        }
        if self.take("str") {
            return Ok(Type::Str);
        }
        if let Some(n) = Number::named(self.current().text) {
            self.index += 1;
            return Ok(Type::Number(n));
        }
        if self.take("Allocator") {
            return Ok(Type::Allocator);
        }
        if self.take("unit") {
            return Ok(Type::Unit);
        }
        if self.take("Buffer") {
            self.expect("[")?;
            self.expect("i32")?;
            self.expect("]")?;
            return Ok(Type::Buffer);
        }
        let exclusive = self.take("edit");
        if exclusive || self.take("view") {
            self.expect("[")?;
            let elem = self.atom(false)?;
            self.expect("]")?;
            return Ok(Type::View(elem, exclusive));
        }
        let result = self.take("Result");
        if result || self.take("Option") {
            self.expect("[")?;
            let payload = self.cell()?;
            let ty = if result {
                self.expect(",")?;
                Type::Result(payload, self.atom(true)?)
            } else {
                Type::Option(payload)
            };
            self.expect("]")?;
            Ok(ty)
        } else {
            if Atom::named(self.current().text).is_some()
                || self.params.contains_key(self.current().text)
            {
                Ok(self.atom(true)?.ty())
            } else {
                self.data_type()
            }
        }
    }
    fn suite(&mut self) -> Checked<()> {
        self.expect(":")?;
        self.expect(NL)?;
        self.expect(INDENT)
    }
    fn function(&mut self, at: Pos, public: bool, name: String) -> Checked<Function> {
        self.expect("(")?;
        let mut params = Vec::new();
        while self.current().text != ")" {
            let p = self.current().at;
            if params.len() == 6 {
                return Err(p.error("expected at most six parameters"));
            }
            let arg = self.local_name()?;
            if params.iter().any(|(n, _)| n == &arg) {
                return Err(p.error("duplicate parameter"));
            }
            self.expect(":")?;
            let ty = self.ty()?;
            if ty == Type::Unit {
                return Err(p.error("unit parameter unsupported"));
            }
            params.push((arg, ty));
            if self.extra.is_none() && params.iter().map(|(_, t)| t.words()).sum::<usize>() > 6 {
                return Err(p.error("parameters exceed six register words"));
            }
            if !self.take(",") {
                break;
            }
        }
        self.expect(")")?;
        self.expect("->")?;
        // An owner-returning factory has one error category, represented
        // by a zero handle. Its success word must be consumed immediately.
        let (result, failure) = if self.current().text == "Result"
            && self.tokens.get(self.index + 2).is_some_and(|t| {
                matches!(t.text, "Vec" | "HashMap" | "String" | "Reader" | "Writer")
            }) {
            self.expect("Result")?;
            self.expect("[")?;
            let Type::Handle(k) = self.ty()? else {
                unreachable!()
            };
            self.expect(",")?;
            let fault = if k.file() {
                Atom::IoError
            } else {
                Atom::AllocError
            };
            if self.atom(true)? != fault {
                return Err(at.error(format!("owner factory requires {fault:?}")));
            }
            self.expect("]")?;
            (Type::Handle(k), Some(fault))
        } else {
            (self.ty()?, None)
        };
        if params
            .iter()
            .map(|p| p.1)
            .chain([result])
            .any(|t| matches!(t,Type::Data(id) if self.catalog.layouts[id].owns_storage()))
        {
            return Err(at.error("owning structs are local, transfer individual Buffer fields"));
        }
        if public
            && params
                .iter()
                .map(|p| p.1)
                .chain([result])
                .any(|t| matches!(t, Type::Data(id) if !self.catalog.layouts[id].public))
        {
            return Err(at.error("public signature exposes a private type"));
        }
        let borrows = if self.take("borrows") {
            self.expect("(")?;
            let mut names = Vec::new();
            loop {
                let n = self.binding_name()?;
                if names.contains(&n) {
                    return Err(at.error("duplicate borrow origin"));
                }
                names.push(n);
                if !self.take(",") {
                    break;
                }
            }
            self.expect(")")?;
            Some(names)
        } else {
            None
        };
        let effects = if self.take("effects") {
            self.expect("(")?;
            let mut set = Effects::new();
            while self.current().text != ")" {
                let t = self.current();
                if !matches!(
                    t.text,
                    "alloc" | "free" | "io" | "block" | "spawn" | "suspend" | "foreign" | "device"
                ) {
                    return Err(t.at.error(format!("unknown effect {}", t.text)));
                }
                if !set.insert(t.text.to_owned()) {
                    return Err(t.at.error("duplicate effect"));
                }
                self.index += 1;
                if !self.take(",") {
                    break;
                }
            }
            self.expect(")")?;
            Some(set)
        } else if public {
            return Err(at.error("public functions require explicit effects(...)"));
        } else {
            None
        };
        self.suite()?;
        let mut contracts = Vec::new();
        while matches!(self.current().text, "requires" | "ensures") {
            let at = self.current().at;
            let post = self.take("ensures");
            if !post {
                self.expect("requires")?;
            }
            self.expect("(")?;
            let condition = self.expr(1, 0)?;
            self.expect(")")?;
            self.expect(NL)?;
            contracts.push(Contract {
                at,
                post,
                condition,
            });
        }
        Ok(Function {
            failure,
            on_demand: self.extra.is_some(),
            borrows,
            effects,
            public,
            at,
            name,
            params,
            result,
            contracts,
            body: self.block(0)?,
        })
    }

    fn annotation(&mut self) -> Checked<Annotation> {
        // File is a local convenience annotation. Signatures retain mode.
        if self.take("File") {
            return Ok(Annotation::File);
        }
        if self.take("Arena") {
            return Ok(Annotation::Arena);
        }
        let head = self.current().text;
        if !matches!(head, "Array" | "view" | "edit" | "ref" | "mutref") {
            return self.ty().map(Annotation::Scalar);
        }
        self.index += 1;
        self.expect("[")?;
        let elem = self.atom(false)?.ty();
        let ty = if head == "Array" {
            self.expect(",")?;
            let size = self.current();
            let n = i32::try_from(integer(size.text, false, size.at)?)
                .map_err(|_| size.at.error("array size outside i32"))?;
            self.index += 1;
            Annotation::Array(elem, n as usize)
        } else {
            if matches!(head, "ref" | "mutref") {
                Annotation::Reference(elem, head == "mutref")
            } else {
                Annotation::View(elem, head == "edit")
            }
        };
        self.expect("]")?;
        Ok(ty)
    }

    fn body(&mut self, depth: usize) -> Checked<Block> {
        self.suite()?;
        self.block(depth + 1)
    }

    // An elif is an if nested in the false arm, with no extra source indentation.
    fn branch(&mut self, depth: usize) -> Checked<Statement> {
        let cond = self.expr(1, 0)?;
        let yes = self.body(depth)?;
        let at = self.current().at;
        let no = if self.take("elif") {
            let kind = self.branch(depth + 1)?;
            Some(Block {
                statements: vec![Stmt { at, kind }],
                end: self.current().at,
            })
        } else if self.take("else") {
            Some(self.body(depth)?)
        } else {
            None
        };
        Ok(Statement::Branch(cond, yes, no))
    }

    fn selection(&mut self, depth: usize) -> Checked<Statement> {
        let subject = self.expr(1, 0)?;
        self.suite()?;
        let mut cases = Vec::new();
        while !self.take(DEDENT) {
            let at = self.current().at;
            self.expect("case")?;
            let mut variant = if self.take("_") {
                "_".into()
            } else {
                self.qualified()?
            };
            let custom = self.take(".");
            if custom {
                let base = self
                    .scope
                    .get(&variant)
                    .cloned()
                    .ok_or_else(|| at.error("unknown enum"))?;
                variant = format!("{base}.{}", self.name()?);
            }
            let parens = self.take("(");
            if !custom && variant != "_" && !parens {
                return Err(at.error("expected a case pattern"));
            }
            let payload = parens && variant != "none";
            let binding = if !payload || self.take("_") {
                None
            } else {
                Some(self.local_name()?)
            };
            if parens {
                self.expect(")")?;
            }
            if variant == "_" && parens {
                return Err(at.error("invalid wildcard"));
            }
            let body = self.body(depth)?;
            cases.push(Case {
                payload,
                at,
                variant,
                binding,
                body,
            });
        }
        Ok(Statement::Match(subject, cases))
    }

    fn block(&mut self, depth: usize) -> Checked<Block> {
        if depth > 64 {
            return Err(self.current().at.error("block nesting limit exceeded"));
        }
        let mut statements = Vec::new();
        while self.current().text != DEDENT {
            let at = self.current().at;
            let kind = if self.take("if") {
                self.branch(depth)?
            } else if self.take("match") {
                self.selection(depth)?
            } else if self.take("while") {
                Statement::While(self.expr(1, 0)?, self.body(depth)?)
            } else if self.take("for") {
                let name = self.local_name()?;
                self.expect("in")?;
                let low = self.expr(1, 0)?;
                let high = if self.take("..") {
                    Some(self.expr(1, 0)?)
                } else {
                    None
                };
                Statement::For(name, low, high, self.body(depth)?)
            } else {
                let simple = self.simple()?;
                self.expect(NL)?;
                simple
            };
            statements.push(Stmt { at, kind });
        }
        let end = self.current().at;
        self.expect(DEDENT)?;
        Ok(Block { statements, end })
    }

    fn simple(&mut self) -> Checked<Statement> {
        let defer = self.take("defer");
        if defer
            || self.modules.contains(self.current().text)
            || self
                .tokens
                .get(self.index + 1)
                .is_some_and(|t| t.text == "(")
                && !matches!(self.current().text, "return" | "let" | "var")
        {
            return Ok(Statement::Invoke(self.expr(1, 0)?, defer));
        }
        if self.take("return") {
            if self.current().text == NL {
                return Ok(Statement::Return(Expr {
                    at: self.current().at,
                    kind: ExprKind::Call("unit".into(), vec![]),
                }));
            }
            return Ok(Statement::Return(self.expr(1, 0)?));
        }
        if self.take("break") {
            return Ok(Statement::Break);
        }
        if self.take("continue") {
            return Ok(Statement::Continue);
        }
        if self.take("pass") {
            return Ok(Statement::Pass);
        }
        let mutable = self.take("var");
        let declared = mutable || self.take("let");
        let name = self.local_name()?;
        if !declared && self.take(".") {
            let mut field = self.binding_name()?;
            while self.take(".") {
                field.push('.');
                field.push_str(&self.binding_name()?);
            }
            self.expect("=")?;
            return Ok(Statement::FieldSet(name, field, self.expr(1, 0)?));
        }
        let ty = if self.take(":") {
            Some(self.annotation()?)
        } else {
            None
        };
        if declared || ty.is_some() {
            self.expect("=")?;
            return Ok(Statement::Bind {
                name,
                mutable,
                ty,
                value: self.expr(1, 0)?,
            });
        }
        let index = if self.take("[") {
            let i = self.expr(1, 0)?;
            self.expect("]")?;
            Some(i)
        } else {
            None
        };
        self.expect("=")?;
        Ok(Statement::Assign(name, index, self.expr(1, 0)?))
    }

    fn expr(&mut self, min_prec: u8, depth: usize) -> Checked<Expr> {
        let at = self.current().at;
        if depth > 64 {
            return Err(at.error("expression nesting limit exceeded"));
        }
        let first = self.index;
        let mut left = self.primary(depth)?;
        while self.take(".") {
            if self.index - first > 256 {
                return Err(at.error("field chain too long"));
            }
            left = Expr {
                at,
                kind: ExprKind::Field(Box::new(left), self.binding_name()?),
            };
        }
        let mut compared = false;
        loop {
            let op = match self.current().text {
                "+" => Op::Add,
                "-" => Op::Sub,
                "*" => Op::Mul,
                "/" => Op::Div,
                "<" => Op::Lt,
                "<=" => Op::Le,
                ">" => Op::Gt,
                ">=" => Op::Ge,
                "==" => Op::Eq,
                "!=" => Op::Ne,
                _ => break,
            };
            if op.precedence() < min_prec {
                break;
            }
            if op.precedence() == 1 {
                if compared {
                    return Err(self.current().at.error("chained comparison unsupported"));
                }
                compared = true;
            }
            // Nested parentheses can hide a long left spine. Count tokens
            // across all subexpressions before extending the tree again.
            if self.index - first > 256 {
                return Err(at.error("expression chain limit exceeded"));
            }
            self.index += 1;
            let right = self.expr(op.precedence() + 1, depth + 1)?;
            left = Expr {
                at,
                kind: ExprKind::Binary(op, Box::new(left), Box::new(right)),
            };
        }
        Ok(left)
    }

    fn primary(&mut self, depth: usize) -> Checked<Expr> {
        let at = self.current().at;
        let kind = if self.current().text.starts_with('"') {
            let value = literals::text(self.current())?;
            self.index += 1;
            ExprKind::Text(value)
        } else if self.take("move") {
            let mut name = self.binding_name()?;
            if self.take(".") {
                name.push('.');
                name.push_str(&self.binding_name()?);
            }
            ExprKind::Move(name)
        } else if self.take("try") {
            ExprKind::Try(Box::new(self.expr(4, depth + 1)?))
        } else if self.take("(") {
            let e = self.expr(1, depth + 1)?;
            self.expect(")")?;
            return Ok(e);
        } else if self.take("[") {
            let mut elements = Vec::new();
            while self.current().text != "]" {
                elements.push(self.expr(1, depth + 1)?);
                if !self.take(",") {
                    break;
                }
            }
            self.expect("]")?;
            ExprKind::Array(elements)
        } else if self.take("True") {
            ExprKind::Bool(true)
        } else if self.take("False") {
            ExprKind::Bool(false)
        } else if self.current().text == "-" || self.current().text.as_bytes()[0].is_ascii_digit() {
            let neg = self.take("-");
            let text = self.current().text;
            if !text.as_bytes()[0].is_ascii_digit() {
                return Err(at.error("expected integer literal"));
            }
            self.index += 1;
            if text.contains('.') {
                ExprKind::Decimal(format!("{}{text}", if neg { "-" } else { "" }))
            } else {
                ExprKind::Int(integer(text, neg, at)?)
            }
        } else {
            let path = self.qualified()?;
            let symbol = self.scope.get(&path).cloned();
            // A missing import must never resolve accidentally to a private
            // entry-module definition through the global signature table.
            if at.file != 0
                && self.current().text == "("
                && symbol.is_none()
                && !builtin(&path)
                && !matches!(path.as_str(), "len" | "view" | "edit" | "slice" | "unit")
            {
                return Err(at.error(format!("unknown module function {path}")));
            }
            let typed = if self.current().text == "["
                && matches!(symbol.as_deref(), Some("__std_vec_new" | "__std_map_new"))
            {
                Some(self.collection(symbol.as_deref() == Some("__std_map_new"))?)
            } else {
                None
            };
            let mut name = path.clone();
            if let Some(base) = &symbol
                && self.catalog.constructors.contains_key(base)
                && self.current().text == "."
                && self
                    .tokens
                    .get(self.index + 2)
                    .is_some_and(|t| t.text == "(")
            {
                self.expect(".")?;
                name = format!("{base}.{}", self.name()?);
            } else if self.current().text == "(" || path.contains('.') {
                name = symbol.unwrap_or(path);
            }
            if self.take("(") {
                let mut args = Vec::new();
                while self.current().text != ")" {
                    args.push(self.expr(1, depth + 1)?);
                    if !self.take(",") {
                        break;
                    }
                }
                self.expect(")")?;
                if name == "custom_allocator"
                    && let Some(Expr {
                        kind: ExprKind::Name(policy),
                        ..
                    }) = args.get_mut(1)
                {
                    if let Some(symbol) = self.scope.get(policy) {
                        *policy = symbol.clone();
                    } else if at.file != 0 && !policy.starts_with("__") {
                        return Err(at.error("unknown module allocator policy"));
                    }
                }
                if let Some(kind) = typed {
                    ExprKind::New(kind, name, args)
                } else {
                    ExprKind::Call(name, args)
                }
            } else if typed.is_some() {
                return Err(at.error("typed constructor needs arguments"));
            } else if self.take("[") {
                // Missing half-open endpoints mean zero and the length of
                // the same named sequence. Neither default re-evaluates it.
                let start = Box::new(if self.current().text == ":" {
                    Expr {
                        at,
                        kind: ExprKind::Int(0),
                    }
                } else {
                    self.expr(1, depth + 1)?
                });
                let item = if self.take(":") {
                    let end = if self.current().text == "]" {
                        let source = Expr {
                            at,
                            kind: ExprKind::Name(name.clone()),
                        };
                        Expr {
                            at,
                            kind: ExprKind::Call("len".into(), vec![source]),
                        }
                    } else {
                        self.expr(1, depth + 1)?
                    };
                    ExprKind::Slice(name, start, Box::new(end))
                } else {
                    ExprKind::Index(name, start)
                };
                self.expect("]")?;
                item
            } else {
                ExprKind::Name(name)
            }
        };
        Ok(Expr { at, kind })
    }
}

fn integer(text: &str, negative: bool, at: Pos) -> Checked<i128> {
    let (radix, digits) = if let Some(s) = text.strip_prefix("0x") {
        (16, s)
    } else if let Some(s) = text.strip_prefix("0b") {
        (2, s)
    } else {
        (10, text)
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || (radix == 10 && text.starts_with('0') && text.len() > 1)
        || !digits.chars().all(|c| c == '_' || c.is_digit(radix))
    {
        return Err(at.error("invalid integer literal"));
    }
    let magnitude = u64::from_str_radix(&digits.replace('_', ""), radix)
        .map_err(|_| at.error("integer magnitude outside u64"))?;
    Ok(if negative {
        -i128::from(magnitude)
    } else {
        i128::from(magnitude)
    })
}
