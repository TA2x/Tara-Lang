//! Static contracts over resolved lexical slots. Each function body is
//! checked at declaration and again for each distinct generic argument list.
pub mod ir;

use std::{collections::HashMap, fmt};

use crate::{
    ast::{BinOp, Expr, ExprKind, Parameter, Reference, Stmt, StmtKind, TypeAnnotation, UnOp},
    diagnostic::{Diagnostic, Span},
    resolver::ResolvedProgram,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Bool,
    Str,
    Nil,
    Function(usize),
    // Exists only while checking a generic definition without actual arguments.
    Unknown,
}

impl From<TypeAnnotation> for Ty {
    fn from(annotation: TypeAnnotation) -> Self {
        match annotation {
            TypeAnnotation::Int => Ty::Int,
            TypeAnnotation::Float => Ty::Float,
            TypeAnnotation::Bool => Ty::Bool,
            TypeAnnotation::Str => Ty::Str,
            TypeAnnotation::Void => Ty::Nil,
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Bool => "bool",
            Ty::Str => "String",
            Ty::Nil => "nil",
            Ty::Function(id) => return write!(f, "fn#{id}"),
            Ty::Unknown => "?",
        })
    }
}

pub fn binary_result(op: &BinOp, left: Ty, right: Ty) -> Option<Ty> {
    use BinOp::*;
    use Ty::*;
    let numeric = |t| matches!(t, Int | Float | Unknown);
    match op {
        Eq | NotEq => Some(Bool),
        LogicalAnd | LogicalOr
            if matches!(left, Bool | Unknown) && matches!(right, Bool | Unknown) =>
        {
            Some(Bool)
        }
        Add if matches!(left, Str | Unknown)
            && matches!(right, Str | Unknown)
            && (left == Str || right == Str) =>
        {
            Some(Str)
        }
        Lt | LtEq | Gt | GtEq if numeric(left) && numeric(right) => Some(Bool),
        Add | Sub | Mul | Div | Mod if numeric(left) && numeric(right) => {
            if left == Float || right == Float {
                Some(Float)
            } else if left == Unknown || right == Unknown {
                Some(Unknown)
            } else {
                Some(Int)
            }
        }
        _ => None,
    }
}

fn require(expected: Ty, actual: Ty, span: Span, context: &str) -> Result<(), Diagnostic> {
    if expected == actual || expected == Ty::Unknown || actual == Ty::Unknown {
        Ok(())
    } else {
        Err(Diagnostic::new(
            "E4001",
            span,
            format!("{context}: expected {expected}, got {actual}"),
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Place {
    scope: usize,
    slot: usize,
}

struct Scope {
    parent: Option<usize>,
    slots: Vec<Ty>,
}

#[derive(Clone, Copy)]
struct Definition<'a> {
    name: &'a str,
    span: Span,
    parent: usize,
    params: &'a [Parameter],
    body: &'a [Stmt],
    result: Option<Ty>,
}

#[derive(Clone, Copy)]
struct Context {
    scope: usize,
    function: usize,
}

#[derive(Default)]
pub struct Checked<'a> {
    scopes: Vec<Scope>,
    definitions: Vec<Definition<'a>>,
    instances: HashMap<(usize, Vec<Ty>), usize>,
    results: Vec<Option<Ty>>,
    // Per-specialization roots and lexical children preserve the resolver's
    // slot numbering without a second annotation on every AST expression.
    roots: Vec<usize>,
    children: HashMap<(usize, u32, bool), usize>,
    entry: &'a [Stmt],
    depth: usize,
}

pub fn check(program: &ResolvedProgram) -> Result<Checked<'_>, Diagnostic> {
    let mut checker = Checked {
        entry: program.statements(),
        ..Checked::default()
    };
    checker.roots.push(0);
    checker.scopes.push(Scope {
        parent: None,
        slots: Vec::new(),
    });
    checker.results.push(Some(Ty::Nil));
    checker.statements(
        Context {
            scope: 0,
            function: 0,
        },
        program.statements(),
    )?;
    Ok(checker)
}

impl<'a> Checked<'a> {
    fn child(&mut self, ctx: Context, span: Span, alternate: bool) -> Context {
        let scope = self.scopes.len();
        self.scopes.push(Scope {
            parent: Some(ctx.scope),
            slots: Vec::new(),
        });
        self.children
            .insert((ctx.scope, span.start, alternate), scope);
        Context { scope, ..ctx }
    }

    fn place(&self, mut scope: usize, name: &Reference) -> Place {
        for _ in 0..name.depth {
            scope = self.scopes[scope].parent.expect("resolved lexical parent");
        }
        Place {
            scope,
            slot: name.slot as usize,
        }
    }

    fn lookup(&self, scope: usize, name: &Reference) -> Ty {
        let place = self.place(scope, name);
        self.scopes[place.scope].slots[place.slot]
    }

    fn instantiate(&mut self, id: usize, args: Vec<Ty>, span: Span) -> Result<Ty, Diagnostic> {
        let def = self.definitions[id];
        let key = (id, args);
        if let Some(&instance) = self.instances.get(&key) {
            return self.results[instance].ok_or_else(||Diagnostic::new("E4004",span,
                format!("recursive call to '{}' needs a return annotation or an earlier base return",def.name)));
        }
        if self.instances.len() >= 4096 {
            return Err(Diagnostic::new(
                "E4005",
                span,
                "function specialization limit exceeded",
            ));
        }
        // Register before descending. Recursive calls reuse this signature.
        let ctx = Context {
            scope: self.scopes.len(),
            function: self.results.len(),
        };
        self.scopes.push(Scope {
            parent: Some(def.parent),
            slots: key.1.clone(),
        });
        self.roots.push(ctx.scope);
        self.results.push(def.result);
        self.instances.insert(key, ctx.function);
        let falls_through = self.statements(ctx, def.body)?;
        if falls_through {
            self.return_type(ctx, Ty::Nil, def.span)?;
        }
        let result = self.results[ctx.function].unwrap_or(Ty::Nil);
        self.results[ctx.function] = Some(result);
        Ok(result)
    }

    fn return_type(&mut self, ctx: Context, ty: Ty, span: Span) -> Result<(), Diagnostic> {
        match self.results[ctx.function] {
            Some(expected) => require(expected, ty, span, "return"),
            None => {
                self.results[ctx.function] = Some(ty);
                Ok(())
            }
        }
    }

    // True means control can reach the next statement. Check unreachable
    // statements too, without letting them reopen a terminated path.
    fn statements(&mut self, ctx: Context, body: &'a [Stmt]) -> Result<bool, Diagnostic> {
        let mut falls_through = true;
        for stmt in body {
            falls_through &= self.statement(ctx, stmt)?;
        }
        Ok(falls_through)
    }

    fn block(
        &mut self,
        ctx: Context,
        span: Span,
        alternate: bool,
        body: &'a [Stmt],
    ) -> Result<bool, Diagnostic> {
        let inner = self.child(ctx, span, alternate);
        self.statements(inner, body)
    }

    fn statement(&mut self, ctx: Context, stmt: &'a Stmt) -> Result<bool, Diagnostic> {
        match &stmt.kind {
            StmtKind::Make { init, .. } => {
                let ty = self.expr(ctx, init)?;
                self.scopes[ctx.scope].slots.push(ty);
            }
            StmtKind::Show { args } => {
                for arg in args {
                    self.expr(ctx, arg)?;
                }
            }
            StmtKind::Return { value } => {
                let ty = match value {
                    Some(v) => self.expr(ctx, v)?,
                    None => Ty::Nil,
                };
                self.return_type(ctx, ty, stmt.span)?;
                return Ok(false);
            }
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                self.condition(ctx, condition)?;
                let yes = self.block(ctx, stmt.span, false, then_body)?;
                let no = match else_body {
                    Some(body) => self.block(ctx, stmt.span, true, body)?,
                    None => true,
                };
                return Ok(yes || no);
            }
            StmtKind::While { condition, body } => {
                self.condition(ctx, condition)?;
                self.block(ctx, stmt.span, false, body)?;
                return Ok(!matches!(condition.kind, ExprKind::Boolean(true)));
            }
            StmtKind::For {
                init,
                condition,
                update,
                body,
            } => {
                let inner = self.child(ctx, stmt.span, false);
                if let Some(init) = init {
                    self.statement(inner, init)?;
                }
                if let Some(cond) = condition {
                    self.condition(inner, cond)?;
                }
                self.block(inner, stmt.span, false, body)?;
                if let Some(update) = update {
                    self.expr(inner, update)?;
                }
                return Ok(condition
                    .as_ref()
                    .is_some_and(|c| !matches!(c.kind, ExprKind::Boolean(true))));
            }
            StmtKind::FuncDef {
                name,
                params,
                body,
                return_type,
            } => {
                let id = self.definitions.len();
                self.scopes[ctx.scope].slots.push(Ty::Function(id));
                self.definitions.push(Definition {
                    name,
                    params,
                    body,
                    parent: ctx.scope,
                    span: stmt.span,
                    result: return_type.map(Ty::from),
                });
                let args = params
                    .iter()
                    .map(|p| p.annotation.map_or(Ty::Unknown, Ty::from))
                    .collect();
                self.instantiate(id, args, stmt.span)?;
            }
            StmtKind::Expression(expr) => {
                self.expr(ctx, expr)?;
            }
        }
        Ok(true)
    }

    fn condition(&mut self, ctx: Context, expr: &Expr) -> Result<(), Diagnostic> {
        require(Ty::Bool, self.expr(ctx, expr)?, expr.span, "condition")
    }

    fn expr(&mut self, ctx: Context, expr: &Expr) -> Result<Ty, Diagnostic> {
        if self.depth >= 128 {
            return Err(Diagnostic::new(
                "E4005",
                expr.span,
                "type checking depth limit exceeded",
            ));
        }
        self.depth += 1;
        let ty = self.expr_inner(ctx, expr);
        self.depth -= 1;
        ty
    }

    fn expr_inner(&mut self, ctx: Context, expr: &Expr) -> Result<Ty, Diagnostic> {
        match &expr.kind {
            ExprKind::Integer(_) => Ok(Ty::Int),
            ExprKind::Float(_) => Ok(Ty::Float),
            ExprKind::Boolean(_) => Ok(Ty::Bool),
            ExprKind::StringLit(_) => Ok(Ty::Str),
            ExprKind::Nil => Ok(Ty::Nil),
            ExprKind::Identifier(name) => Ok(self.lookup(ctx.scope, name)),
            ExprKind::Assignment { name, value } => {
                let expected = self.lookup(ctx.scope, name);
                let actual = self.expr(ctx, value)?;
                require(expected, actual, expr.span, &name.text)?;
                Ok(actual)
            }
            ExprKind::Grouped(inner) => self.expr(ctx, inner),
            ExprKind::UnaryOp {
                op: UnOp::Not,
                operand,
            } => {
                self.condition(ctx, operand)?;
                Ok(Ty::Bool)
            }
            ExprKind::UnaryOp {
                op: UnOp::Neg,
                operand,
            } => {
                let ty = self.expr(ctx, operand)?;
                if matches!(ty, Ty::Int | Ty::Float | Ty::Unknown) {
                    Ok(ty)
                } else {
                    Err(Diagnostic::new(
                        "E4001",
                        expr.span,
                        format!("cannot negate {ty}"),
                    ))
                }
            }
            ExprKind::BinaryOp { left, op, right } => {
                if matches!(op, BinOp::LogicalAnd | BinOp::LogicalOr) {
                    self.condition(ctx, left)?;
                    self.condition(ctx, right)?;
                    return Ok(Ty::Bool);
                }
                let lhs = self.expr(ctx, left)?;
                let rhs = self.expr(ctx, right)?;
                binary_result(op, lhs, rhs).ok_or_else(|| {
                    Diagnostic::new(
                        "E4001",
                        expr.span,
                        format!("cannot apply {op:?} to {lhs} and {rhs}"),
                    )
                })
            }
            ExprKind::Call { callee, args } => {
                let target = self.lookup(ctx.scope, callee);
                let Ty::Function(id) = target else {
                    if target == Ty::Unknown {
                        for arg in args {
                            self.expr(ctx, arg)?;
                        }
                        return Ok(Ty::Unknown);
                    }
                    return Err(Diagnostic::new(
                        "E4002",
                        expr.span,
                        format!("'{}' is not a function", callee.text),
                    ));
                };
                let def = self.definitions[id];
                if args.len() != def.params.len() {
                    return Err(Diagnostic::new(
                        "E4002",
                        expr.span,
                        format!(
                            "'{}' expects {} arg(s), got {}",
                            callee.text,
                            def.params.len(),
                            args.len()
                        ),
                    )
                    .related(def.span));
                }
                let mut types = Vec::with_capacity(args.len());
                for (param, arg) in def.params.iter().zip(args) {
                    let actual = self.expr(ctx, arg)?;
                    if let Some(annotation) = param.annotation {
                        require(
                            annotation.into(),
                            actual,
                            arg.span,
                            &format!("'{}' argument '{}'", callee.text, param.name),
                        )
                        .map_err(|err| err.related(param.span))?;
                        types.push(annotation.into());
                    } else {
                        types.push(actual);
                    }
                }
                self.instantiate(id, types, expr.span)
            }
        }
    }
}
