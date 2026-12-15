//! Bind each use once. Slot order matches the interpreter's declaration order.
//! A branch or loop body always has its own frame, so skipping it cannot
//! leave gaps in its parent's slots.
use crate::{
    ast::{Expr, ExprKind, Program, Reference, Stmt, StmtKind},
    diagnostic::{Diagnostic, Span},
};
use std::collections::HashMap;
use std::rc::Rc;

pub struct ResolvedProgram(Program);

impl ResolvedProgram {
    pub fn statements(&self) -> &[Stmt] {
        &self.0.stmts
    }
}

pub fn resolve(mut program: Program) -> Result<ResolvedProgram, Diagnostic> {
    let mut resolver = Resolver {
        scopes: vec![HashMap::new()],
        function_root: 0,
    };
    resolver.statements(&mut program.stmts)?;
    Ok(ResolvedProgram(program))
}

struct Resolver {
    scopes: Vec<HashMap<Rc<str>, (u32, Span)>>,
    function_root: usize,
}

impl Resolver {
    fn declare(&mut self, name: &Rc<str>, span: Span, loop_header: bool) -> Result<(), Diagnostic> {
        if !loop_header {
            for scope in self.scopes[self.function_root..].iter().rev() {
                if let Some((_, previous)) = scope.get(name) {
                    return Err(Diagnostic::new(
                        "E2002",
                        span,
                        format!("'{name}' already declared. Use `{name} = ...` to update it"),
                    )
                    .related(*previous));
                }
            }
        }
        let scope = self.scopes.last_mut().unwrap();
        scope.insert(Rc::clone(name), (scope.len() as u32, span));
        Ok(())
    }

    fn bind(&self, reference: &mut Reference, span: Span, kind: &str) -> Result<(), Diagnostic> {
        for (depth, scope) in self.scopes.iter().rev().enumerate() {
            if let Some(&(slot, _)) = scope.get(reference.text.as_ref()) {
                reference.depth = depth as u32;
                reference.slot = slot;
                return Ok(());
            }
        }
        Err(Diagnostic::new(
            "E2001",
            span,
            format!(
                "undefined {kind} '{}'. Declare it before use",
                reference.text
            ),
        ))
    }

    fn statements(&mut self, stmts: &mut [Stmt]) -> Result<(), Diagnostic> {
        for stmt in stmts {
            self.statement(stmt)?;
        }
        Ok(())
    }

    fn block(&mut self, body: &mut [Stmt]) -> Result<(), Diagnostic> {
        self.scopes.push(HashMap::new());
        self.statements(body)?;
        self.scopes.pop();
        Ok(())
    }

    fn statement(&mut self, stmt: &mut Stmt) -> Result<(), Diagnostic> {
        match &mut stmt.kind {
            StmtKind::Make { name, init } => {
                self.expr(init, 0)?;
                self.declare(name, stmt.span, false)?;
            }
            StmtKind::Show { args } => {
                for arg in args {
                    self.expr(arg, 0)?;
                }
            }
            StmtKind::Return { value } => {
                if let Some(expr) = value {
                    self.expr(expr, 0)?;
                }
            }
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                self.expr(condition, 0)?;
                self.block(then_body)?;
                if let Some(other) = else_body {
                    self.block(other)?;
                }
            }
            StmtKind::While { condition, body } => {
                self.expr(condition, 0)?;
                self.block(body)?;
            }
            StmtKind::For {
                init,
                condition,
                update,
                body,
            } => {
                self.scopes.push(HashMap::new());
                if let Some(stmt) = init {
                    if let StmtKind::Make { name, init } = &mut stmt.kind {
                        self.expr(init, 0)?;
                        self.declare(name, stmt.span, true)?;
                    } else {
                        self.statement(stmt)?;
                    }
                }
                if let Some(expr) = condition {
                    self.expr(expr, 0)?;
                }
                if let Some(expr) = update {
                    self.expr(expr, 0)?;
                }
                self.block(body)?;
                self.scopes.pop();
            }
            StmtKind::FuncDef {
                name, params, body, ..
            } => {
                // Bind before checking the body so direct recursion works.
                self.declare(name, stmt.span, false)?;
                let outer = self.function_root;
                self.function_root = self.scopes.len();
                self.scopes.push(HashMap::new());
                for param in params {
                    self.declare(&param.name, param.span, false)?;
                }
                self.statements(body)?;
                self.scopes.pop();
                self.function_root = outer;
            }
            StmtKind::Expression(expr) => self.expr(expr, 0)?,
        }
        Ok(())
    }

    fn expr(&self, expr: &mut Expr, depth: usize) -> Result<(), Diagnostic> {
        // Iteratively parsed binary chains can still form deep trees.
        if depth >= 128 {
            return Err(Diagnostic::new(
                "E2003",
                expr.span,
                "expression nesting limit exceeded",
            ));
        }
        match &mut expr.kind {
            ExprKind::Identifier(name) => self.bind(name, expr.span, "variable")?,
            ExprKind::Assignment { name, value } => {
                self.bind(name, expr.span, "variable")?;
                self.expr(value, depth + 1)?;
            }
            ExprKind::BinaryOp { left, right, .. } => {
                self.expr(left, depth + 1)?;
                self.expr(right, depth + 1)?;
            }
            ExprKind::UnaryOp { operand, .. } | ExprKind::Grouped(operand) => {
                self.expr(operand, depth + 1)?
            }
            ExprKind::Call { callee, args } => {
                // Ordinary declarations take precedence over builtins.
                let builtin = match self.bind(callee, expr.span, "function") {
                    Ok(()) => None,
                    Err(err) => Some(crate::ast::Builtin::named(&callee.text).ok_or(err)?),
                };
                for arg in args.iter_mut() {
                    self.expr(arg, depth + 1)?;
                }
                if let Some(op) = builtin {
                    expr.kind = ExprKind::Builtin {
                        op,
                        args: std::mem::take(args),
                    };
                }
            }
            ExprKind::Builtin { .. } => unreachable!("already resolved"),
            ExprKind::Integer(_)
            | ExprKind::Float(_)
            | ExprKind::StringLit(_)
            | ExprKind::Boolean(_)
            | ExprKind::Nil => {}
        }
        Ok(())
    }
}
