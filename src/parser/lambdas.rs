//! Anonymous functions reuse named functions' resolver, specialization
//! and capture rules. Generated names cannot be spelled in Tara source.
use super::*;

impl Parser<'_> {
    pub(super) fn lambda_prefix(&mut self) -> bool {
        match self.peek_kind() {
            TokenKind::Func => true,
            TokenKind::Identifier(_) => self.next_kind() == TokenKind::Arrow,
            TokenKind::LeftParen => {
                // Only a comma-separated parameter list followed by =>
                // commits to a lambda. Leave grouped expressions untouched.
                let mut token = self.lexer.next_token().kind;
                while matches!(token, TokenKind::Identifier(_)) {
                    token = self.lexer.next_token().kind;
                    if token != TokenKind::Comma {
                        break;
                    }
                    token = self.lexer.next_token().kind;
                }
                let arrow = token == TokenKind::RightParen
                    && self.lexer.next_token().kind == TokenKind::Arrow;
                self.lexer.rewind_after(&self.current);
                arrow
            }
            _ => false,
        }
    }

    pub(super) fn lambda(&mut self) -> Result<Expr, Diagnostic> {
        let span = self.current.span;
        let name: Rc<str> = format!("#lambda{}", span.start).into();
        let declaration = if self.check(&TokenKind::Func) {
            self.advance();
            self.function_body(false, name.clone(), None)?
        } else {
            let params = if self.check(&TokenKind::LeftParen) {
                self.plain_signature(None)?.0
            } else {
                vec![self.parse_parameter()?]
            };
            self.expect(TokenKind::Arrow)?;
            let outer_types = std::mem::take(&mut self.generics);
            let body = if self.check(&TokenKind::LeftBrace) {
                self.function_block(Returns::Ordinary)?
            } else {
                let start = self.lambdas.len();
                let value = self.parse_expr()?;
                let mut body = self.lambdas.split_off(start);
                body.push(Stmt::new(
                    value.span,
                    StmtKind::Return { value: Some(value) },
                ));
                body
            };
            self.generics = outer_types;
            StmtKind::FuncDef {
                native: None,
                generics: Box::default(),
                public: false,
                name: name.clone(),
                return_type: None,
                params,
                body,
            }
        };
        self.lambdas.push(Stmt::new(span, declaration));
        Ok(Expr::new(span, ExprKind::Identifier(Reference::from(name))))
    }
}
