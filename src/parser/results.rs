//! Readable Result syntax lowers to ordinary cases, returns and matches.
//! No runtime exception mechanism or separate error stack is needed.
use super::*;
use crate::ast::MatchArm;
use crate::diagnostic::Span;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Returns {
    Ordinary,
    Throws,
    ThrowsVoid,
}

impl Parser<'_> {
    pub(super) fn sum_annotation(
        &mut self,
        result: bool,
        success: TypeAnnotation,
        error: TypeAnnotation,
    ) -> Result<TypeAnnotation, Diagnostic> {
        let family = if result {
            Family::Result
        } else {
            Family::Option
        };
        let payloads = [success, error];
        if let Some((i, def)) = self
            .enums
            .iter()
            .enumerate()
            .find(|(_, d)| d.family == family && d.payloads == payloads)
        {
            return Ok(def.annotation(i as u16));
        }
        if self.enums.len() >= 4096 {
            return Err(self.error("enum type limit exceeded"));
        }
        let id = self.enums.len() as u16;
        let def = crate::ast::EnumDef {
            name: if result { "#Result" } else { "#Option" }.into(),
            family,
            variants: vec![],
            payloads: payloads.to_vec(),
        };
        let ty = def.annotation(id);
        self.enums.push(def);
        Ok(ty)
    }

    // These words are contextual. In particular, an existing function
    // called try(x) or a binding named throw still parses as before.
    pub(super) fn next_kind(&mut self) -> TokenKind {
        let next = self.lexer.next_token();
        self.lexer.rewind_after(&self.current);
        next.kind
    }

    pub(super) fn result_signature(
        &mut self,
        result: Option<TypeAnnotation>,
    ) -> Result<(Option<TypeAnnotation>, Returns), Diagnostic> {
        if !self.word("throws") {
            return Ok((result, Returns::Ordinary));
        }
        let span = self.advance().span;
        let Some(success) = result else {
            return Err(Diagnostic::new(
                "E4603",
                span,
                "write a success type before throws, for example ': int throws' or ': void throws'",
            ));
        };
        if matches!(
            success,
            TypeAnnotation::Sum(..) | TypeAnnotation::Template(_)
        ) {
            return Err(Diagnostic::new(
                "E4603",
                span,
                "write the plain success type before throws, for example ': int throws'",
            ));
        }
        let error = if self.peek_is_type() || matches!(self.peek_kind(), TokenKind::Identifier(_)) {
            self.payload_type(false)?
        } else {
            TypeAnnotation::Str
        };
        let style = if success == TypeAnnotation::Void {
            Returns::ThrowsVoid
        } else {
            Returns::Throws
        };
        Ok((Some(self.sum_annotation(true, success, error)?), style))
    }

    pub(super) fn function_block(&mut self, style: Returns) -> Result<Vec<Stmt>, Diagnostic> {
        let outer = self.returns.replace(style);
        let mut body = self.parse_block()?;
        if style == Returns::ThrowsVoid
            && !matches!(body.last().map(|s| &s.kind), Some(StmtKind::Return { .. }))
        {
            let span = self.current.span;
            body.push(Stmt::new(span, self.success(span, None)?));
        }
        self.returns = outer;
        Ok(body)
    }

    fn outcome(span: Span, tag: u16, value: Option<Expr>) -> StmtKind {
        StmtKind::Return {
            value: Some(Expr::new(
                span,
                ExprKind::Case(Family::Result, tag, value.map(Box::new)),
            )),
        }
    }

    pub(super) fn success(&self, span: Span, value: Option<Expr>) -> Result<StmtKind, Diagnostic> {
        let needs_value = self.returns == Some(Returns::Throws);
        if needs_value != value.is_some() {
            return Err(Diagnostic::new(
                "E4603",
                span,
                if value.is_some() {
                    "a void throws function succeeds with a bare return or by reaching the end"
                } else {
                    "return a success value or throw an error"
                },
            ));
        }
        Ok(Self::outcome(span, 0, value))
    }

    pub(super) fn starts_throw(&mut self) -> bool {
        if !self.word("throw") {
            return false;
        }
        matches!(self.returns, Some(Returns::Throws | Returns::ThrowsVoid))
            || matches!(
                self.next_kind(),
                TokenKind::StringLit(_)
                    | TokenKind::Identifier(_)
                    | TokenKind::Integer(_)
                    | TokenKind::Float(_)
                    | TokenKind::Boolean(_)
                    | TokenKind::Char(_)
            )
    }

    pub(super) fn parse_throw(&mut self) -> Result<StmtKind, Diagnostic> {
        let span = self.advance().span;
        if !matches!(self.returns, Some(Returns::Throws | Returns::ThrowsVoid)) {
            return Err(Diagnostic::new(
                "E4603",
                span,
                "throw needs a function declared with throws",
            ));
        }
        if matches!(
            self.peek_kind(),
            TokenKind::RightBrace | TokenKind::Semicolon | TokenKind::Eof
        ) {
            return Err(Diagnostic::new("E4603", span, "throw needs an error value"));
        }
        Ok(Self::outcome(span, 1, Some(self.parse_expr()?)))
    }

    fn result_arm(&mut self, span: Span, tag: u16) -> Result<MatchArm, Diagnostic> {
        let at = self.current.span;
        let name = if tag == 1 && self.check(&TokenKind::LeftBrace) {
            "_".into()
        } else {
            self.expect_ident()?
        };
        let binding = Expr::new(at, ExprKind::Identifier(Reference::from(name)));
        let pattern = Expr::new(
            span,
            ExprKind::Case(Family::Result, tag, Some(Box::new(binding))),
        );
        Ok(MatchArm {
            span,
            pattern: Some(pattern),
            body: self.parse_block()?,
        })
    }

    pub(super) fn try_catch(&mut self, expr: Expr) -> Result<StmtKind, Diagnostic> {
        let ExprKind::Try(value) = expr.kind else {
            unreachable!()
        };
        let mut arms = Vec::with_capacity(2);
        if self.word("as") {
            let span = self.advance().span;
            arms.push(self.result_arm(span, 0)?);
        }
        if !self.word("catch") {
            return Err(Diagnostic::new(
                "E4603",
                self.current.span,
                "expected catch after the success block",
            ));
        }
        let span = self.advance().span;
        arms.push(self.result_arm(span, 1)?);
        // Without an 'as' block success is ignored. A wildcard handles
        // both void and non-void results and releases any owned payload.
        if arms.len() == 1 {
            arms.push(MatchArm {
                span: expr.span,
                pattern: None,
                body: vec![],
            });
        }
        Ok(StmtKind::Match {
            value: *value,
            arms,
        })
    }
}
