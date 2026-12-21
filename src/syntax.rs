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
    Call(String, Vec<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
}

impl Expr {
    /// Only a name compared to a constant narrows a range in P0.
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
pub struct Binding {
    pub at: Pos,
    pub name: String,
    pub ty: Type,
    pub value: Expr,
}
pub struct Block {
    pub bindings: Vec<Binding>,
    pub exit: Exit,
}
pub enum Exit {
    Return(Pos, Expr),
    Branch(Expr, Box<Block>, Box<Block>),
}
pub struct Function {
    pub at: Pos,
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub result: Type,
    pub contracts: Vec<Contract>,
    pub body: Block,
}
