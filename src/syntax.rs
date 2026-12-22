//! Source-level representation. Every diagnostic refers to one-based source positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    I32,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Op {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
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
            Self::Mul => 3,
            _ => 1,
        }
    }
}

pub struct Expr {
    pub at: Pos,
    pub kind: ExprKind,
}
pub enum ExprKind {
    Int(i32),
    Bool(bool),
    Name(String),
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
            return Some((name, *op, *x));
        }
        None
    }
}

pub struct Contract {
    pub at: Pos,
    pub post: bool,
    pub condition: Expr,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Annotation {
    Scalar(Type),
    Array(Type, usize),
    View(Type, bool),
}
pub struct Block {
    pub statements: Vec<Stmt>,
    pub end: Pos,
}
pub struct Stmt {
    pub at: Pos,
    pub kind: Statement,
}
pub enum Statement {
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
    For(String, Expr, Expr, Block),
    Break,
    Continue,
    Pass,
}
pub struct Function {
    pub at: Pos,
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub result: Type,
    pub contracts: Vec<Contract>,
    pub body: Block,
}
