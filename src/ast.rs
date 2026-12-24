use crate::diagnostic::Span;
use std::rc::Rc;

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

pub const MAX_TYPE_PARAMS: usize = 16;

pub type Expr = Node<ExprKind>;
pub type Stmt = Node<StmtKind>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TypeAnnotation {
    Param(u8),
    ArrayParam(u8),
    Enum(u16),
    Sum(u16, bool),
    Template(u16),
    Record(u16, bool),
    Object(u16),
    Weak(u16),
    Fixed(tara::format::Kind),
    Array(tara::format::Kind),
    Int,
    Float,
    Bool,
    Str,
    Json,
    Char,
    Text,
    Void,
}

impl TypeAnnotation {
    pub fn parameter(self) -> Option<usize> {
        match self {
            Self::Param(i) | Self::ArrayParam(i) => Some(i as usize),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Constraint {
    Number,
    Integer,
    Object(u16),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeParameter {
    pub bounds: Box<[Constraint]>,
    pub name: Rc<str>,
    pub span: Span,
}

// Keep the spelling for diagnostics. Resolution fills both indices before execution.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub text: Rc<str>,
    pub member: Option<Rc<str>>,
    pub depth: u32,
    pub slot: u32,
}

impl From<Rc<str>> for Reference {
    fn from(text: Rc<str>) -> Self {
        Self {
            text,
            member: None,
            depth: 0,
            slot: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Variant(u16, Rc<str>),
    Case(Family, u16, Option<Box<Expr>>),
    Construct(u16, Vec<Expr>),
    Integer(i64),
    Wide(u128),
    Cast {
        target: tara::format::Kind,
        operand: Box<Expr>,
    },
    Float(f64),
    StringLit(String),
    Char(char),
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
    Propagate(Box<Expr>),
    Try(Box<Expr>),

    Builtin {
        op: Builtin,
        args: Vec<Expr>,
    },
    Call {
        type_args: Box<[TypeAnnotation]>,
        callee: Reference,
        args: Vec<Expr>,
    },
}

impl Expr {
    pub fn variable(&self) -> Option<&Reference> {
        self.place().filter(|r| r.member.is_none())
    }

    fn place(&self) -> Option<&Reference> {
        match &self.kind {
            ExprKind::Identifier(r) => Some(r),
            ExprKind::Grouped(inner) => inner.place(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Builtin {
    Spawn,
    Await,
    Yield,
    Sleep,
    Range,
    SumRange,
    Sum,
    Contains,
    Sort,
    Reverse,
    Weak,
    Alive,
    Upgrade,
    Array,
    Text,
    Move,
    Clone,
    Len,
    Get,
    Set,
    Push,
    View,
    ViewMut,
}

impl Builtin {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "spawn" | "#spawn" => Self::Spawn,
            "await" | "#await" => Self::Await,
            "yield" => Self::Yield,
            "sleep" => Self::Sleep,
            "#Collections.Range" => Self::Range,
            "#Collections.Sum" => Self::Sum,
            "#Collections.Contains" => Self::Contains,
            "#Collections.Sort" => Self::Sort,
            "#Collections.Reverse" => Self::Reverse,
            "weak" => Self::Weak,
            "alive" => Self::Alive,
            "upgrade" => Self::Upgrade,
            "array" => Self::Array,
            "text" => Self::Text,
            "move" => Self::Move,
            "clone" => Self::Clone,
            "len" => Self::Len,
            "get" => Self::Get,
            "set" => Self::Set,
            "push" => Self::Push,
            "view" => Self::View,
            "view_mut" => Self::ViewMut,
            _ => return None,
        })
    }

    pub fn source(self, arg: &Expr) -> Option<&Reference> {
        match self {
            Self::Sum
            | Self::Contains
            | Self::Reverse
            | Self::Sort
            | Self::Len
            | Self::Get
            | Self::Set
            | Self::Push
            | Self::Clone => arg.place(),
            _ => arg.variable(),
        }
    }

    pub fn needs_place(self) -> bool {
        !matches!(
            self,
            Self::Spawn
                | Self::Await
                | Self::Yield
                | Self::Sleep
                | Self::Range
                | Self::SumRange
                | Self::Array
                | Self::Text
                | Self::Weak
                | Self::Alive
                | Self::Upgrade
        )
    }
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

impl BinOp {
    pub fn fixed_code(&self) -> tara::format::Code {
        use tara::format::Code::*;
        match self {
            Self::Add => AddN,
            Self::Sub => SubN,
            Self::Mul => MulN,
            Self::Div => DivN,
            Self::Mod => RemN,
            Self::Lt => LtN,
            Self::LtEq => LeN,
            Self::Gt => GtN,
            Self::GtEq => GeN,
            _ => unreachable!("not a fixed-width arithmetic or ordering operation"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub span: Span,
    pub name: Rc<str>,
    pub annotation: Option<TypeAnnotation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub span: Span,
    pub pattern: Option<Expr>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    // Run a base initializer in its own lexical scope, using the same
    // uninitialized field slots as the derived constructor.
    BaseInit {
        base: u16,
        params: Vec<Parameter>,
        args: Vec<Expr>,
        body: Vec<Stmt>,
    },
    // Constructor fields start as uninitialized frame slots. The verifier
    // requires every path to initialize them before construction.
    FieldSlot {
        name: Rc<str>,
        ty: TypeAnnotation,
    },
    Match {
        value: Expr,
        arms: Vec<MatchArm>,
    },
    Make {
        name: Rc<str>,
        annotation: Option<TypeAnnotation>,
        constant: bool,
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
        native: Option<Rc<str>>,
        generics: Box<[TypeParameter]>,
        public: bool,
        name: Rc<str>,
        return_type: Option<TypeAnnotation>,
        params: Vec<Parameter>,
        body: Vec<Stmt>,
    },

    Expression(Expr),
}

impl MatchArm {
    pub fn binding(&self) -> Option<(&Rc<str>, u16)> {
        let ExprKind::Case(_, tag, Some(payload)) = &self.pattern.as_ref()?.kind else {
            return None;
        };
        let name = &payload.variable()?.text;
        (&**name != "_").then_some((name, *tag))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Named(u16),
    Option,
    Result,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDef {
    pub family: Family,
    pub payloads: Vec<TypeAnnotation>,
    pub name: Rc<str>,
    pub variants: Vec<Rc<str>>,
}

impl EnumDef {
    pub fn annotation(&self, id: u16) -> TypeAnnotation {
        if self.payloads.iter().any(|p| p.parameter().is_some()) {
            TypeAnnotation::Template(id)
        } else if self.payloads.is_empty() {
            TypeAnnotation::Enum(id)
        } else {
            TypeAnnotation::Sum(
                id,
                self.payloads.iter().any(|t| {
                    matches!(
                        t,
                        TypeAnnotation::Array(_)
                            | TypeAnnotation::Text
                            | TypeAnnotation::Record(_, true)
                    )
                }),
            )
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Method {
    pub params: Vec<Option<TypeAnnotation>>,
    pub result: Option<TypeAnnotation>,
    pub public: bool,
    pub dynamic: bool,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecordDef {
    pub abstract_type: bool,
    pub is_trait: bool,
    pub name: Rc<str>,
    pub fields: Vec<(Rc<str>, TypeAnnotation)>,
    pub unique: bool,
    pub class: bool,
    pub base: Option<u16>,
    pub supers: Vec<u16>,
    pub constructor: Option<usize>,
    pub methods: std::collections::BTreeMap<Rc<str>, Method>,
    pub private: std::collections::HashSet<Rc<str>>,
}

impl RecordDef {
    pub fn method<'a>(defs: &'a [Self], id: u16, name: &str) -> Option<&'a Method> {
        Self::class_method(defs, id, name).or_else(|| {
            defs[id as usize]
                .supers
                .iter()
                .map(|&i| &defs[i as usize])
                .filter(|def| def.is_trait)
                .filter_map(|def| def.methods.get(name))
                .min_by_key(|method| method.required)
        })
    }
    pub fn class_method<'a>(defs: &'a [Self], mut id: u16, name: &str) -> Option<&'a Method> {
        loop {
            let def = &defs[id as usize];
            if let Some(method) = def.methods.get(name) {
                return Some(method);
            }
            id = def.base?;
        }
    }
    // Check abstract initializers like concrete ones, without materializing
    // a class instance. Only concrete constructors can be named by a user.
    pub fn construction(&self, id: u16) -> TypeAnnotation {
        if self.abstract_type {
            TypeAnnotation::Record(id, self.unique)
        } else {
            self.annotation(id)
        }
    }

    pub fn annotation(&self, id: u16) -> TypeAnnotation {
        if self.class {
            TypeAnnotation::Object(id)
        } else {
            TypeAnnotation::Record(id, self.unique)
        }
    }
}

/// File-local aliases and names for globally unique declarations. Used
/// only during resolution, after the parser has assigned nominal type IDs.
#[derive(Default, Debug, PartialEq, Clone)]
pub struct Bindings {
    pub globals: std::collections::HashMap<Rc<str>, Rc<str>>,
    pub reserved: std::collections::HashSet<Rc<str>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub enums: Vec<EnumDef>,
    pub records: Vec<RecordDef>,
    pub stmts: Vec<Stmt>,
    pub modules: std::collections::BTreeMap<u32, Bindings>,
}

impl Program {
    pub fn new() -> Self {
        Self {
            stmts: Vec::new(),
            modules: Default::default(),
            records: Vec::new(),
            enums: vec![],
        }
    }
}
