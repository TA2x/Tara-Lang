//! Lower a pull loop to a scoped source binding, while and exhaustive
//! Option match. A return exits the surrounding function as usual.
use super::*;
use crate::ast::MatchArm;

impl Parser<'_> {
    pub(super) fn for_each(&mut self) -> Result<StmtKind, Diagnostic> {
        let span = self.current.span;
        let item = self.expect_ident()?;
        if !self.word("in") {
            return Err(self.error("expected 'in' after the loop variable"));
        }
        let end = self.advance().span;
        let source = self.parse_expr()?;
        let iterator = format!("#source{}", span.start);
        let more = format!("#more{}", span.start);
        let body = self.parse_block()?;
        let ident = |name: Rc<str>| Expr::new(span, ExprKind::Identifier(Reference::from(name)));
        let flag = |v| Expr::new(span, ExprKind::Boolean(v));
        let binding = |name: &str, init| {
            Stmt::new(
                span,
                StmtKind::Make {
                    name: name.into(),
                    annotation: None,
                    constant: false,
                    init,
                },
            )
        };
        let next = Expr::new(
            span,
            ExprKind::Call {
                callee: Reference::from(Rc::from(iterator.as_str())),
                args: vec![],
                type_args: Box::default(),
            },
        );
        let stop = Expr::new(
            end,
            ExprKind::Assignment {
                name: Reference::from(Rc::from(more.as_str())),
                value: Box::new(flag(false)),
            },
        );
        let arms = vec![
            MatchArm {
                span,
                pattern: Some(Expr::new(
                    span,
                    ExprKind::Case(Family::Option, 0, Some(Box::new(ident(item)))),
                )),
                body,
            },
            MatchArm {
                span: end,
                pattern: Some(Expr::new(end, ExprKind::Case(Family::Option, 1, None))),
                body: vec![Stmt::new(end, StmtKind::Expression(stop))],
            },
        ];
        let loop_body = Stmt::new(span, StmtKind::Match { value: next, arms });
        let pull = Stmt::new(
            span,
            StmtKind::While {
                condition: ident(more.as_str().into()),
                body: vec![loop_body],
            },
        );
        Ok(StmtKind::If {
            condition: flag(true),
            then_body: vec![binding(&iterator, source), binding(&more, flag(true)), pull],
            else_body: None,
        })
    }
}
