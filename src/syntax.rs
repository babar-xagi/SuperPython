//! Source-level representation. Every diagnostic refers to one-based source positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pos {
    pub file: usize,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug)]
pub struct Diagnostic {
    pub at: Pos,
    pub message: String,
}

impl Pos {
    pub fn error(self, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            at: self,
            message: message.into(),
        }
    }
}

pub type Checked<T> = Result<T, Diagnostic>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Resource {
    Vec(Atom),
    String,
    HashMap(Atom, Atom),
    File,
    Writer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Type {
    // Linear transport words are never ordinary source scalars.
    Handle(Resource),
    Number(crate::numeric::Number),
    Str,
    Data(usize),
    Unit,
    Allocator,
    Buffer,
    View(Atom, bool),
    I32,
    Bool,
    Fault(Atom),
    Option(Atom),
    Result(Atom, Atom),
}

/// One-word payloads in the preview. Standard errors carry a distinct
/// category code even after propagation into Error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Atom {
    Integer(crate::numeric::Number),
    I32,
    Bool,
    Overflow,
    Arithmetic,
    Bounds,
    AllocError,
    IoError,
    Error,
}
impl Atom {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "i32" => Self::I32,
            "bool" => Self::Bool,
            "Overflow" => Self::Overflow,
            "Arithmetic" => Self::Arithmetic,
            "IoError" => Self::IoError,
            "AllocError" => Self::AllocError,
            "Bounds" => Self::Bounds,
            "Error" => Self::Error,
            _ => return None,
        })
    }
    pub fn code(self) -> Option<i32> {
        match self {
            Self::Overflow => Some(1),
            Self::Arithmetic => Some(2),
            Self::Bounds => Some(3),
            Self::AllocError => Some(4),
            Self::IoError => Some(5),
            _ => None,
        }
    }
    pub fn ty(self) -> Type {
        match self {
            Self::I32 => Type::I32,
            Self::Bool => Type::Bool,
            Self::Integer(n) => Type::Number(n),
            _ => Type::Fault(self),
        }
    }
    pub fn propagates_to(self, target: Self) -> bool {
        self == target || (self.code().is_some() && target == Self::Error)
    }
}
impl Type {
    pub fn memory(self) -> bool {
        matches!(self, Self::Buffer | Self::View(..))
    }
    pub fn words(self) -> usize {
        if self.memory() || matches!(self, Self::Data(_) | Self::Str) {
            2
        } else {
            1
        }
    }
    pub fn tagged(self) -> bool {
        matches!(self, Self::Option(_) | Self::Result(..))
    }
    pub fn primitive(self) -> Option<Atom> {
        match self {
            Self::I32 => Some(Atom::I32),
            Self::Bool => Some(Atom::Bool),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Math {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}
impl Math {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "checked_add" => Self::Add,
            "checked_sub" => Self::Sub,
            "checked_mul" => Self::Mul,
            "checked_div" => Self::Div,
            "checked_rem" => Self::Rem,
            _ => return None,
        })
    }
    pub fn error(self) -> Atom {
        match self {
            Self::Div | Self::Rem => Atom::Arithmetic,
            _ => Atom::Overflow,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Op {
    pub fn accepts(self, a: Type, b: Type) -> bool {
        if let Type::Number(n) = a {
            return a == b && (!matches!(self, Self::Div) || n.float());
        }
        if self == Self::Div {
            return false;
        }
        if a == Type::I32 && b == Type::I32 {
            return true;
        }
        if !matches!(self, Self::Eq | Self::Ne) {
            return false;
        }
        match (a, b) {
            (Type::Bool, Type::Bool) => true,
            // A widened standard error retains its original category.
            (Type::Fault(x), Type::Fault(y)) => x.propagates_to(y) || y.propagates_to(x),
            _ => false,
        }
    }
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Eq => "==",
            Self::Ne => "!=",
        }
    }
    pub fn precedence(self) -> u8 {
        match self {
            Self::Add | Self::Sub => 2,
            Self::Mul | Self::Div => 3,
            _ => 1,
        }
    }
}

#[derive(Clone, serde::Serialize)]
pub struct Expr {
    pub at: Pos,
    pub kind: ExprKind,
}
#[derive(Clone, serde::Serialize)]
pub enum ExprKind {
    New(Resource, String, Vec<Expr>),
    Field(Box<Expr>, String),
    Move(String),
    Int(i128),
    Decimal(String),
    Text(String),
    Bool(bool),
    Name(String),
    Try(Box<Expr>),
    Array(Vec<Expr>),
    Index(String, Box<Expr>),
    Slice(String, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
}

impl Expr {
    /// Contracts restrict a named scalar by a literal.
    pub fn bound(&self) -> Option<(&str, Op, i32)> {
        if let ExprKind::Binary(op, l, r) = &self.kind
            && op.precedence() == 1
            && let (ExprKind::Name(name), ExprKind::Int(x)) = (&l.kind, &r.kind)
        {
            return Some((name, *op, (*x).try_into().ok()?));
        }
        None
    }
}

#[derive(serde::Serialize)]
pub struct Contract {
    pub at: Pos,
    pub post: bool,
    pub condition: Expr,
}
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Annotation {
    File,
    Arena,
    Scalar(Type),
    Array(Type, usize),
    View(Type, bool),
    Reference(Type, bool),
}
#[derive(serde::Serialize)]
pub struct Block {
    pub statements: Vec<Stmt>,
    pub end: Pos,
}
#[derive(serde::Serialize)]
pub struct Stmt {
    pub at: Pos,
    pub kind: Statement,
}
#[derive(serde::Serialize)]
pub struct Case {
    pub payload: bool,
    pub at: Pos,
    pub variant: String,
    pub binding: Option<String>,
    pub body: Block,
}
#[derive(serde::Serialize)]
pub enum Statement {
    FieldSet(String, String, Expr),
    Invoke(Expr, bool),
    Match(Expr, Vec<Case>),
    Bind {
        name: String,
        mutable: bool,
        ty: Option<Annotation>,
        value: Expr,
    },
    Assign(String, Option<Expr>, Expr),
    Return(Expr),
    Branch(Expr, Block, Option<Block>),
    While(Expr, Block),
    For(String, Expr, Option<Expr>, Block),
    Break,
    Continue,
    Pass,
}
#[derive(serde::Serialize)]
pub struct Function {
    pub on_demand: bool,
    pub failure: Option<Atom>,
    pub borrows: Option<Vec<String>>,
    pub effects: Option<Effects>,
    pub public: bool,
    pub at: Pos,
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub result: Type,
    pub contracts: Vec<Contract>,
    pub body: Block,
}

pub type Effects = std::collections::BTreeSet<String>;

// Each concrete layout gets a nominal identity. The spelling of a type
// variable never reaches the native ABI or the ownership checker.
#[derive(Default)]
pub struct Catalog {
    pub extended: std::collections::HashSet<String>,
    pub names: std::collections::HashMap<String, String>,
    pub layouts: Vec<Layout>,
    pub types: std::collections::HashMap<String, usize>,
    pub constructors: std::collections::HashMap<String, Vec<usize>>,
    pub generics: std::collections::HashMap<String, Vec<String>>,
}

#[derive(serde::Serialize)]
pub struct Layout {
    pub at: Pos,
    pub width: usize,
    pub base: String,
    pub name: String,
    pub public: bool,
    pub variants: bool,
    pub members: Vec<(String, Option<Type>)>,
}

impl Layout {
    pub fn owns_storage(&self) -> bool {
        self.members.iter().any(|(_, t)| *t == Some(Type::Buffer))
    }
}

impl Resource {
    pub fn file(self) -> bool {
        matches!(self, Self::File | Self::Writer)
    }
    pub fn module(self) -> &'static str {
        match self {
            Self::Vec(_) => "vec",
            Self::HashMap(..) => "map",
            Self::String => "string",
            Self::File | Self::Writer => "fs",
        }
    }
}

impl std::fmt::Display for Resource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cell = |a: Atom| match a {
            Atom::Integer(n) => format!("{n:?}").to_lowercase(),
            _ => format!("{a:?}").to_lowercase(),
        };
        match *self {
            Self::Vec(t) => write!(f, "Vec[{}]", cell(t)),
            Self::HashMap(k, v) => write!(f, "HashMap[{}, {}]", cell(k), cell(v)),
            Self::String => f.write_str("String"),
            Self::File => f.write_str("Reader"),
            Self::Writer => f.write_str("Writer"),
        }
    }
}
