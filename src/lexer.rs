use crate::diagnostic::Span;
use crate::token::{Token, TokenKind};
use std::collections::HashSet;
use std::rc::Rc;
use tara::format::Kind;

pub struct Lexer<'src> {
    source: &'src str,
    cursor: usize,
    base: u32,
    // Only keep the interning table through parsing. The AST owns the
    // remaining references, one backing allocation per distinct name.
    names: HashSet<Rc<str>>,
}

impl<'src> Lexer<'src> {
    pub fn new(source: &'src str) -> Self {
        Self {
            source,
            cursor: 0,
            base: 0,
            names: HashSet::new(),
        }
    }

    pub fn file(file: &'src crate::project::File) -> Self {
        Self {
            cursor: file.body,
            base: file.base,
            ..Self::new(&file.text)
        }
    }

    // Rewind a speculative type-argument list without copying the interner.
    pub fn rewind_after(&mut self, token: &Token) {
        self.cursor = (token.span.end - self.base) as usize;
    }

    pub fn next_token(&mut self) -> Token {
        loop {
            self.skip_whitespace();

            let start = self.cursor as u32;

            let kind = match self.peek() {
                None => TokenKind::Eof,
                Some('#') => {
                    self.skip_comment();
                    continue;
                }
                Some('\'') => self.scan_char(),
                Some('"') => self.scan_string(),

                Some(ch @ ('+' | '-' | '*' | '/' | '%')) if self.peek_next() == Some('=') => {
                    self.advance();
                    self.advance();
                    TokenKind::Compound(ch)
                }
                Some('+') => {
                    self.advance();
                    TokenKind::Plus
                }
                Some('-') => {
                    self.advance();
                    TokenKind::Minus
                }
                Some('*') => {
                    self.advance();
                    TokenKind::Star
                }
                Some('/') => {
                    self.advance();
                    TokenKind::Slash
                }
                Some('%') => {
                    self.advance();
                    TokenKind::Percent
                }
                Some('&') => {
                    self.advance();
                    if self.peek() == Some('&') {
                        self.advance();
                        TokenKind::AndAnd
                    } else {
                        TokenKind::Unknown('&')
                    }
                }
                Some('|') => {
                    self.advance();
                    if self.peek() == Some('|') {
                        self.advance();
                        TokenKind::OrOr
                    } else {
                        TokenKind::Unknown('|')
                    }
                }
                Some('(') => {
                    self.advance();
                    TokenKind::LeftParen
                }
                Some(')') => {
                    self.advance();
                    TokenKind::RightParen
                }
                Some('{') => {
                    self.advance();
                    TokenKind::LeftBrace
                }
                Some('}') => {
                    self.advance();
                    TokenKind::RightBrace
                }
                Some(';') => {
                    self.advance();
                    TokenKind::Semicolon
                }
                Some(':') => {
                    self.advance();
                    TokenKind::Colon
                }
                Some('?') => {
                    self.advance();
                    TokenKind::Question
                }
                Some('.') => {
                    self.advance();
                    TokenKind::Dot
                }
                Some(',') => {
                    self.advance();
                    TokenKind::Comma
                }
                Some('=') => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::DoubleEqual
                    } else if self.peek() == Some('>') {
                        self.advance();
                        TokenKind::Arrow
                    } else {
                        TokenKind::Equal
                    }
                }
                Some('!') => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::NotEqual
                    } else {
                        TokenKind::Not
                    }
                }
                Some('<') => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::LessEqual
                    } else {
                        TokenKind::Less
                    }
                }
                Some('>') => {
                    self.advance();
                    if self.peek() == Some('=') {
                        self.advance();
                        TokenKind::GreaterEqual
                    } else {
                        TokenKind::Greater
                    }
                }

                Some(ch) if ch.is_ascii_digit() => self.scan_number(),
                Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => self.scan_word(),
                Some(ch) => {
                    self.advance();
                    TokenKind::Unknown(ch)
                }
            };

            return Token {
                kind,
                span: Span {
                    start: start + self.base,
                    end: self.cursor as u32 + self.base,
                },
            };
        }
    }

    fn scan_number(&mut self) -> TokenKind {
        let start = self.cursor;

        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.advance();
        }

        let is_float =
            self.peek() == Some('.') && self.peek_next().is_some_and(|c| c.is_ascii_digit());

        if is_float {
            self.advance();
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.advance();
            }
            let text = &self.source[start..self.cursor];
            match text.parse::<f64>() {
                Ok(n) if n.is_finite() => TokenKind::Float(n),
                _ => TokenKind::Invalid("float literal out of range"),
            }
        } else {
            let text = &self.source[start..self.cursor];
            match text.parse() {
                Ok(n) => TokenKind::Integer(n),
                Err(_) => TokenKind::Invalid("integer literal out of range"),
            }
        }
    }

    fn scan_word(&mut self) -> TokenKind {
        let start = self.cursor;

        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            self.advance();
        }

        let word = &self.source[start..self.cursor];

        match word {
            "match" => TokenKind::Match,
            "enum" => TokenKind::Enum,
            "struct" => TokenKind::Struct,
            "abstract" => TokenKind::Abstract,
            "virtual" => TokenKind::Virtual,
            "override" => TokenKind::Override,
            "trait" => TokenKind::Trait,
            "class" => TokenKind::Class,
            "private" => TokenKind::Private,
            "public" => TokenKind::Public,
            "const" => TokenKind::Const,
            "make" => TokenKind::Make,
            "show" => TokenKind::Show,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "return" => TokenKind::Return,
            "func" => TokenKind::Func,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "true" => TokenKind::Boolean(true),
            "false" => TokenKind::Boolean(false),
            "nil" => TokenKind::Nil,
            "int" | "int64" => TokenKind::TypeInt,
            "float" | "float64" => TokenKind::TypeFloat,
            "int8" => TokenKind::Fixed(Kind::I8),
            "int16" => TokenKind::Fixed(Kind::I16),
            "int32" => TokenKind::Fixed(Kind::I32),
            "int128" => TokenKind::Fixed(Kind::I128),
            "byte" | "uint8" => TokenKind::Fixed(Kind::U8),
            "uint16" => TokenKind::Fixed(Kind::U16),
            "uint32" => TokenKind::Fixed(Kind::U32),
            "uint64" => TokenKind::Fixed(Kind::U64),
            "uint128" => TokenKind::Fixed(Kind::U128),
            "float32" => TokenKind::Fixed(Kind::F32),
            "bool" => TokenKind::TypeBool,
            "Text" => TokenKind::TypeText,
            "char" => TokenKind::TypeChar,
            "Json" => TokenKind::TypeJson,
            "String" => TokenKind::TypeString,
            "void" => TokenKind::TypeVoid,
            _ => {
                if let Some(existing) = self.names.get(word) {
                    TokenKind::Identifier(Rc::clone(existing))
                } else {
                    let name: Rc<str> = word.into();
                    self.names.insert(Rc::clone(&name));
                    TokenKind::Identifier(name)
                }
            }
        }
    }

    fn scan_char(&mut self) -> TokenKind {
        self.advance();
        let value = match self.advance() {
            Some('\\') => match self.advance() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c @ ('\\' | '\'' | '"')) => c,
                _ => return TokenKind::Invalid("invalid character escape"),
            },
            Some('\'' | '\n' | '\r') | None => return TokenKind::Invalid("expected one character"),
            Some(c) => c,
        };
        if self.peek() != Some('\'') {
            return TokenKind::Invalid("character literal must contain one Unicode scalar");
        }
        self.advance();
        TokenKind::Char(value)
    }

    fn scan_string(&mut self) -> TokenKind {
        self.advance(); // opening "
        let mut buf = String::new();

        while let Some(ch) = self.peek() {
            match ch {
                '"' => {
                    self.advance();
                    return TokenKind::StringLit(buf);
                }
                '\\' => {
                    self.advance();
                    match self.peek() {
                        Some('n') => {
                            self.advance();
                            buf.push('\n');
                        }
                        Some('t') => {
                            self.advance();
                            buf.push('\t');
                        }
                        Some('r') => {
                            self.advance();
                            buf.push('\r');
                        }
                        Some('\\') => {
                            self.advance();
                            buf.push('\\');
                        }
                        Some('"') => {
                            self.advance();
                            buf.push('"');
                        }
                        Some(unk) => {
                            buf.push('\\');
                            buf.push(unk);
                            self.advance();
                        }
                        None => break,
                    }
                }
                _ => {
                    buf.push(ch);
                    self.advance();
                }
            }
        }

        TokenKind::Invalid("unterminated string literal")
    }

    fn peek(&self) -> Option<char> {
        self.source[self.cursor..].chars().next()
    }

    fn peek_next(&self) -> Option<char> {
        self.source[self.cursor..].chars().nth(1)
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.source[self.cursor..].chars().next()?;
        self.cursor += ch.len_utf8();
        Some(ch)
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.advance();
        }
    }

    fn skip_comment(&mut self) {
        while self.peek().is_some_and(|c| c != '\n') {
            self.advance();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_names_share_storage_after_parsing() {
        let mut lexer = Lexer::new("counter other counter");
        let mut next_name = || match lexer.next_token().kind {
            TokenKind::Identifier(name) => name,
            _ => panic!("expected an identifier"),
        };
        let first = next_name();
        let other = next_name();
        let last = next_name();
        drop(lexer);
        assert!(Rc::ptr_eq(&first, &last));
        assert!(!Rc::ptr_eq(&first, &other));
        assert_eq!(Rc::strong_count(&first), 2);
    }
}
