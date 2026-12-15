use crate::diagnostic::Span;

// Focus on the token introducing the operation, so a nested error
// highlights the exact operator or name even across multiple lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Node<T> {
    pub span: Span,
    pub kind: T,
}

impl<T> Node<T> {
    pub fn new(span: Span, kind: T) -> Self {
        Self { span, kind }
    }
}

pub type Expr = Node<ExprKind>;
pub type Stmt = Node<StmtKind>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TypeAnnotation {
    Int,
    Float,
    Bool,
    Str,
    Void,
}

// Keep the spelling for diagnostics. Resolution fills both indices before execution.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub text: Box<str>,
    pub depth: u32,
    pub slot: u32,
}

impl From<String> for Reference {
    fn from(text: String) -> Self {
        Self {
            text: text.into_boxed_str(),
            depth: 0,
            slot: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Integer(i64),
    Float(f64),
    StringLit(String),
    Boolean(bool),
    Nil,
    Identifier(Reference),

    Assignment {
        name: Reference,
        value: Box<Expr>,
    },

    BinaryOp {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
    },

    UnaryOp {
        op: UnOp,
        operand: Box<Expr>,
    },

    Grouped(Box<Expr>),

    Call {
        callee: Reference,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    LogicalAnd,
    LogicalOr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub span: Span,
    pub name: String,
    pub annotation: Option<TypeAnnotation>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Make {
        name: String,
        init: Expr,
    },

    Show {
        args: Vec<Expr>,
    },

    Return {
        value: Option<Expr>,
    },

    If {
        condition: Expr,
        then_body: Vec<Stmt>,
        else_body: Option<Vec<Stmt>>,
    },

    While {
        condition: Expr,
        body: Vec<Stmt>,
    },

    For {
        init: Option<Box<Stmt>>,
        condition: Option<Expr>,
        update: Option<Box<Expr>>,
        body: Vec<Stmt>,
    },

    FuncDef {
        name: String,
        return_type: Option<TypeAnnotation>,
        params: Vec<Parameter>,
        body: Vec<Stmt>,
    },

    Expression(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub stmts: Vec<Stmt>,
}

impl Program {
    pub fn new() -> Self {
        Self { stmts: Vec::new() }
    }
}
