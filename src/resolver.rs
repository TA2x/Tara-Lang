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
    pub fn enums(&self) -> &[crate::ast::EnumDef] {
        &self.0.enums
    }
    pub fn records(&self) -> &[crate::ast::RecordDef] {
        &self.0.records
    }
    pub fn statements(&self) -> &[Stmt] {
        &self.0.stmts
    }
}

pub fn resolve(mut program: Program) -> Result<ResolvedProgram, Diagnostic> {
    let mut resolver = Resolver {
        modules: &program.modules,
        scopes: vec![HashMap::new()],
        function_root: 0,
        base_root: 0,
        receiver: None,
        initializing: false,
        enums: &program.enums,
        records: &program.records,
    };
    resolver.statements(&mut program.stmts)?;
    program.modules.clear();
    Ok(ResolvedProgram(program))
}

struct Binding {
    slot: u32,
    declaration: Span,
    constant: bool,
}
enum Access {
    Read,
    Write,
    Call,
}

struct Resolver<'a> {
    modules: &'a std::collections::BTreeMap<u32, crate::ast::Bindings>,
    enums: &'a [crate::ast::EnumDef],
    records: &'a [crate::ast::RecordDef],
    scopes: Vec<HashMap<Rc<str>, Binding>>,
    function_root: usize,
    base_root: usize,
    receiver: Option<u16>,
    initializing: bool,
}

impl Resolver<'_> {
    fn declare(
        &mut self,
        name: &Rc<str>,
        span: Span,
        loop_header: bool,
        constant: bool,
    ) -> Result<(), Diagnostic> {
        if self
            .modules
            .range(..=span.start)
            .next_back()
            .is_some_and(|(_, m)| m.reserved.contains(name))
        {
            return Err(Diagnostic::new(
                "E4704",
                span,
                format!("'{name}' is already bound to an import or type"),
            ));
        }
        if matches!(&**name, "Some" | "None" | "Ok" | "Err")
            || self.records.iter().any(|r| r.name == *name)
            || self.enums.iter().any(|e| e.name == *name)
        {
            return Err(Diagnostic::new(
                "E2002",
                span,
                format!("'{name}' is a type name"),
            ));
        }
        if !loop_header {
            for scope in self.scopes[self.function_root..].iter().rev() {
                if let Some(previous) = scope.get(name) {
                    return Err(Diagnostic::new(
                        "E2002",
                        span,
                        format!("'{name}' already declared. Use `{name} = ...` to update it"),
                    )
                    .related(previous.declaration));
                }
            }
        }
        let scope = self.scopes.last_mut().unwrap();
        scope.insert(
            Rc::clone(name),
            Binding {
                slot: scope.len() as u32,
                declaration: span,
                constant,
            },
        );
        Ok(())
    }

    fn bind(
        &self,
        reference: &mut Reference,
        span: Span,
        access: Access,
    ) -> Result<(), Diagnostic> {
        for (depth, scope) in self.scopes.iter().rev().enumerate() {
            let index = self.scopes.len() - 1 - depth;
            // An inlined initializer shares field slots with the child,
            // but cannot see any of the child's ordinary bindings.
            if index != 0 && index < self.base_root && !reference.text.starts_with('#') {
                continue;
            }
            // Locals and parameters win. Look for an implicit field
            // before falling through to declarations outside the method.
            if index == self.function_root
                && reference.member.is_none()
                && !scope.contains_key(&reference.text)
                && !matches!(access, Access::Call)
                && self.receiver.is_some_and(|id| {
                    self.records[id as usize]
                        .fields
                        .iter()
                        .any(|(n, _)| n == &reference.text)
                })
            {
                reference.member = Some(std::mem::replace(&mut reference.text, "self".into()));
            }
            if index == self.function_root && self.receiver.is_some() && &*reference.text == "self"
            {
                if self.initializing {
                    let Some(member) = reference.member.take() else {
                        return Err(Diagnostic::new(
                            "E4300",
                            span,
                            "self is unavailable until init finishes",
                        ));
                    };
                    let mut ancestor = self.receiver.and_then(|id| self.records[id as usize].base);
                    while let Some(id) = ancestor {
                        let parent = &self.records[id as usize];
                        if parent.private.contains(&member) {
                            return Err(Diagnostic::new(
                                "E4301",
                                span,
                                format!("'{}.{member}' is private", parent.name),
                            ));
                        }
                        ancestor = parent.base;
                    }
                    reference.text = format!("#{member}").into();
                } else if matches!(access, Access::Write) && reference.member.is_none() {
                    return Err(Diagnostic::new("E4300", span, "cannot reassign self"));
                }
            }
            // Only a file-scope lookup crosses the module boundary.
            // A parameter or local with the same name still wins.
            let key = if index == 0 {
                self.modules
                    .range(..=span.start)
                    .next_back()
                    .and_then(|(_, m)| m.globals.get(&reference.text))
                    .unwrap_or(&reference.text)
            } else {
                &reference.text
            };
            if let Some(binding) = scope.get(key.as_ref()) {
                // Preserve the parent's original choice of built-in if a
                // global with that name appeared between the two classes.
                if index == 0 && self.base_root != 0 && binding.declaration.start > span.start {
                    continue;
                }
                if matches!(access, Access::Write) && binding.constant {
                    return Err(Diagnostic::new(
                        "E4001",
                        span,
                        format!("cannot assign to constant '{}'", reference.text),
                    )
                    .related(binding.declaration));
                }
                reference.depth = depth as u32;
                reference.slot = binding.slot;
                return Ok(());
            }
        }
        let kind = if matches!(access, Access::Call) {
            "function"
        } else {
            "variable"
        };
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
            StmtKind::BaseInit {
                base,
                params,
                args,
                body,
            } => {
                for arg in args {
                    self.expr(arg, 0)?;
                }
                let outer = self.function_root;
                let receiver = self.receiver.replace(*base);
                let outer_base = self.base_root;
                self.function_root = self.scopes.len();
                self.base_root = self.function_root;
                self.scopes.push(HashMap::new());
                for p in params {
                    self.declare(&p.name, p.span, false, false)?;
                }
                self.statements(body)?;
                self.scopes.pop();
                self.base_root = outer_base;
                self.function_root = outer;
                self.receiver = receiver;
            }
            StmtKind::FieldSlot { name, .. } => self.declare(name, stmt.span, false, false)?,
            StmtKind::Make {
                name,
                init,
                constant,
                ..
            } => {
                if self.initializing && &**name == "self" {
                    return Err(Diagnostic::new(
                        "E4300",
                        stmt.span,
                        "self is reserved in init",
                    ));
                }
                self.expr(init, 0)?;
                self.declare(name, stmt.span, false, *constant)?;
            }
            StmtKind::Show { args } => {
                for arg in args {
                    self.expr(arg, 0)?;
                }
            }
            StmtKind::Return { value } => {
                if self.initializing
                    && !matches!(
                        value,
                        Some(Expr {
                            kind: ExprKind::Construct(..),
                            ..
                        })
                    )
                {
                    return Err(Diagnostic::new(
                        "E4300",
                        stmt.span,
                        "init returns the constructed object automatically",
                    ));
                }
                if let Some(expr) = value {
                    self.expr(expr, 0)?;
                }
            }
            StmtKind::Match { value, arms } => {
                self.expr(value, 0)?;
                for arm in arms {
                    self.scopes.push(HashMap::new());
                    if let Some((name, _)) = arm.binding() {
                        self.declare(name, arm.span, false, false)?;
                    }
                    self.statements(&mut arm.body)?;
                    self.scopes.pop();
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
                    if let StmtKind::Make {
                        name,
                        init,
                        constant,
                        ..
                    } = &mut stmt.kind
                    {
                        self.expr(init, 0)?;
                        self.declare(name, stmt.span, true, *constant)?;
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
                name,
                params,
                body,
                return_type,
                ..
            } => {
                // Bind before checking the body so direct recursion works.
                self.declare(name, stmt.span, false, name.contains("::"))?;
                let outer = self.function_root;
                let receiver = self.receiver;
                let initializing = self.initializing;
                self.initializing = name.ends_with("#init");
                self.receiver = if self.initializing {
                    let Some(
                        crate::ast::TypeAnnotation::Object(id)
                        | crate::ast::TypeAnnotation::Record(id, _),
                    ) = return_type
                    else {
                        unreachable!()
                    };
                    Some(*id)
                } else if name.contains('.') {
                    use crate::ast::TypeAnnotation::*;
                    let Some(Record(id, _) | Object(id)) = params[0].annotation else {
                        unreachable!()
                    };
                    Some(id)
                } else {
                    None
                };
                self.function_root = self.scopes.len();
                self.scopes.push(HashMap::new());
                for param in params {
                    self.declare(&param.name, param.span, false, false)?;
                }
                self.statements(body)?;
                self.scopes.pop();
                self.function_root = outer;
                self.receiver = receiver;
                self.initializing = initializing;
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
            ExprKind::Construct(_, args) => {
                for arg in args {
                    self.expr(arg, depth + 1)?;
                }
            }
            ExprKind::Identifier(name) => self.bind(name, expr.span, Access::Read)?,
            ExprKind::Assignment { name, value } => {
                self.bind(name, expr.span, Access::Write)?;
                self.expr(value, depth + 1)?;
            }
            ExprKind::BinaryOp { left, right, .. } => {
                self.expr(left, depth + 1)?;
                self.expr(right, depth + 1)?;
            }
            ExprKind::Cast { operand, .. }
            | ExprKind::UnaryOp { operand, .. }
            | ExprKind::Try(operand)
            | ExprKind::Propagate(operand)
            | ExprKind::Grouped(operand) => self.expr(operand, depth + 1)?,
            ExprKind::Call {
                callee,
                args,
                type_args,
            } => {
                if callee.member.is_some() {
                    self.bind(callee, expr.span, Access::Write)?;
                    for arg in args {
                        self.expr(arg, depth + 1)?;
                    }
                    return Ok(());
                }
                // Ordinary declarations take precedence over builtins.
                let builtin = match self.bind(callee, expr.span, Access::Call) {
                    Ok(()) => None,
                    Err(err) => {
                        let name = self
                            .modules
                            .range(..=expr.span.start)
                            .next_back()
                            .and_then(|(_, m)| m.globals.get(&callee.text))
                            .unwrap_or(&callee.text);
                        Some(crate::ast::Builtin::named(name).ok_or(err)?)
                    }
                };
                for arg in args.iter_mut() {
                    self.expr(arg, depth + 1)?;
                }
                if let Some(op) = builtin {
                    if !type_args.is_empty() {
                        return Err(Diagnostic::new(
                            "E4501",
                            expr.span,
                            "built-ins do not take type arguments",
                        ));
                    }
                    // Fold only resolved built-ins. A shadowing user function
                    // named Range or Sum must keep its ordinary semantics.
                    use crate::ast::Builtin;
                    if op == Builtin::Sum && args.len() == 1 {
                        if let ExprKind::Builtin {
                            op: Builtin::Range,
                            args: bounds,
                        } = &mut args[0].kind
                        {
                            expr.kind = ExprKind::Builtin {
                                op: Builtin::SumRange,
                                args: std::mem::take(bounds),
                            };
                            return Ok(());
                        }
                    }
                    expr.kind = ExprKind::Builtin {
                        op,
                        args: std::mem::take(args),
                    };
                }
            }
            ExprKind::Builtin { .. } => unreachable!("already resolved"),
            ExprKind::Case(_, _, Some(payload)) => self.expr(payload, depth + 1)?,
            ExprKind::Case(_, _, None)
            | ExprKind::Variant(..)
            | ExprKind::Wide(_)
            | ExprKind::Integer(_)
            | ExprKind::Float(_)
            | ExprKind::Char(_)
            | ExprKind::StringLit(_)
            | ExprKind::Boolean(_)
            | ExprKind::Nil => {}
        }
        Ok(())
    }
}
