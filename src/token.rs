use crate::diagnostic::Span;
use std::fmt;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Literals
    Integer(u128),
    Float(f64),
    Boolean(bool),
    Nil,
    StringLit(String),
    Identifier(Rc<str>),

    // Keywords
    Make,
    Const,
    Match,
    Arrow,
    Enum,
    Struct,
    Class,
    Trait,
    Override,
    Virtual,
    Abstract,
    Private,
    Dot,
    Question,
    Public,
    Compound(char),
    Show,
    If,
    Else,
    While,
    For,
    Return,
    Func,
    And,
    Or,

    // Type names used by function declarations
    Fixed(tara::format::Kind),
    TypeInt,
    TypeFloat,
    TypeBool,
    TypeString,
    TypeJson,
    TypeText,
    TypeChar,
    Char(char),
    TypeVoid,

    // Arithmetic
    Plus,
    Minus,
    Star,
    Slash,
    Percent,

    // Logical operators
    AndAnd,
    OrOr,

    // Assignment / comparison / logical
    Equal,
    DoubleEqual,
    NotEqual,
    Not,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,

    // Delimiters
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    Semicolon,
    Colon,
    Comma,

    Eof,
    Unknown(char),
    Invalid(&'static str),
}

impl TokenKind {
    pub fn display(&self) -> String {
        match self {
            TokenKind::Integer(n) => n.to_string(),
            TokenKind::Float(f) => f.to_string(),
            TokenKind::Boolean(b) => b.to_string(),
            TokenKind::Nil => "nil".into(),
            TokenKind::StringLit(s) => format!("\"{}\"", s),
            TokenKind::Identifier(s) => s.to_string(),
            TokenKind::Match => "match".into(),
            TokenKind::Arrow => "=>".into(),
            TokenKind::Enum => "enum".into(),
            TokenKind::Abstract => "abstract".into(),
            TokenKind::Virtual => "virtual".into(),
            TokenKind::Override => "override".into(),
            TokenKind::Trait => "trait".into(),
            TokenKind::Class => "class".into(),
            TokenKind::Private => "private".into(),
            TokenKind::Struct => "struct".into(),
            TokenKind::Question => "?".into(),
            TokenKind::Dot => ".".into(),
            TokenKind::Public => "public".into(),
            TokenKind::Compound(ch) => format!("{ch}="),
            TokenKind::Const => "const".into(),
            TokenKind::Make => "make".into(),
            TokenKind::Show => "show".into(),
            TokenKind::If => "if".into(),
            TokenKind::Else => "else".into(),
            TokenKind::While => "while".into(),
            TokenKind::For => "for".into(),
            TokenKind::Return => "return".into(),
            TokenKind::Func => "func".into(),
            TokenKind::And => "and".into(),
            TokenKind::Or => "or".into(),
            TokenKind::Fixed(k) => k.numeric_name().into(),
            TokenKind::TypeInt => "int".into(),
            TokenKind::TypeFloat => "float".into(),
            TokenKind::TypeBool => "bool".into(),
            TokenKind::TypeText => "Text".into(),
            TokenKind::TypeChar => "char".into(),
            TokenKind::Char(ch) => format!("{ch:?}"),
            TokenKind::TypeJson => "Json".into(),
            TokenKind::TypeString => "String".into(),
            TokenKind::TypeVoid => "void".into(),
            TokenKind::Plus => "+".into(),
            TokenKind::Minus => "-".into(),
            TokenKind::Star => "*".into(),
            TokenKind::Slash => "/".into(),
            TokenKind::Percent => "%".into(),
            TokenKind::AndAnd => "&&".into(),
            TokenKind::OrOr => "||".into(),
            TokenKind::Equal => "=".into(),
            TokenKind::DoubleEqual => "==".into(),
            TokenKind::Not => "!".into(),
            TokenKind::NotEqual => "!=".into(),
            TokenKind::Less => "<".into(),
            TokenKind::LessEqual => "<=".into(),
            TokenKind::Greater => ">".into(),
            TokenKind::GreaterEqual => ">=".into(),
            TokenKind::LeftParen => "(".into(),
            TokenKind::RightParen => ")".into(),
            TokenKind::LeftBrace => "{".into(),
            TokenKind::RightBrace => "}".into(),
            TokenKind::Semicolon => ";".into(),
            TokenKind::Colon => ":".into(),
            TokenKind::Comma => ",".into(),
            TokenKind::Eof => "<EOF>".into(),
            TokenKind::Invalid(message) => (*message).into(),
            TokenKind::Unknown(c) => c.to_string(),
        }
    }
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.display())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}
