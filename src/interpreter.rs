use crate::ast::{BinOp, Expr, ExprKind, Parameter, Program, Stmt, StmtKind, TypeAnnotation, UnOp};
use crate::diagnostic::{Diagnostic, Span};
use std::{collections::HashMap, io::Write, rc::Rc};

// A call consumes at least a statement and an expression frame. Leave
// headroom for the Rust debug build on targets with a 1 MiB main stack.
const MAX_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq)]
enum Value<'a> {
    Integer(i64),
    Float(f64),
    Str(Rc<str>),
    Bool(bool),
    Func {
        params: &'a [Parameter],
        body: &'a [Stmt],
        return_type: Option<TypeAnnotation>,
        defining_scope: ScopeId,
    },
    Nil,
}

impl Value<'_> {
    fn check_type(&self, annotation: Option<TypeAnnotation>) -> Result<(), String> {
        let expected = match (annotation, self) {
            (None, _)
            | (Some(TypeAnnotation::Int), Self::Integer(_))
            | (Some(TypeAnnotation::Float), Self::Float(_))
            | (Some(TypeAnnotation::Bool), Self::Bool(_))
            | (Some(TypeAnnotation::Str), Self::Str(_))
            | (Some(TypeAnnotation::Void), Self::Nil) => return Ok(()),
            (Some(TypeAnnotation::Int), _) => "int",
            (Some(TypeAnnotation::Float), _) => "float",
            (Some(TypeAnnotation::Bool), _) => "bool",
            (Some(TypeAnnotation::Str), _) => "String",
            (Some(TypeAnnotation::Void), _) => "nil",
        };
        let actual = match self {
            Self::Integer(_) => "int",
            Self::Float(_) => "float",
            Self::Bool(_) => "bool",
            Self::Str(_) => "String",
            Self::Nil => "nil",
            Self::Func { .. } => "function",
        };
        Err(format!("expected {expected}, got {actual}"))
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Nil => false,
            Value::Integer(n) => *n != 0,
            Value::Float(f) => *f != 0.0,
            _ => true,
        }
    }
}

impl std::fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Integer(n) => write!(f, "{n}"),
            Self::Float(n) => write!(f, "{n}"),
            Self::Str(s) => f.write_str(s),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Func { .. } => f.write_str("<func>"),
            Self::Nil => f.write_str("nil"),
        }
    }
}

#[derive(Debug)]
enum Signal<'a> {
    Continue,
    Return(Value<'a>),
}

// A stack slot may be reused after return. The generation prevents a nested
// function from silently binding to a different invocation in that slot.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScopeId {
    index: usize,
    generation: u64,
}

#[derive(Default)]
struct Scope<'a> {
    generation: u64,
    parent: Option<usize>,
    function_root: bool,
    bindings: HashMap<&'a str, (Value<'a>, Option<TypeAnnotation>)>,
}

pub struct Interpreter<'a> {
    scopes: Vec<Scope<'a>>,
    generation: u64,
    depth: usize,
    failure: Option<Span>,
}

impl<'a> Interpreter<'a> {
    pub fn new() -> Self {
        Self {
            scopes: vec![Scope::default()],
            generation: 0,
            depth: 0,
            failure: None,
        }
    }

    fn current(&self) -> usize {
        self.scopes.len() - 1
    }

    fn scoped(
        &mut self,
        parent: usize,
        function_root: bool,
        run: impl FnOnce(&mut Self) -> Result<Signal<'a>, String>,
    ) -> Result<Signal<'a>, String> {
        self.generation += 1;
        self.scopes.push(Scope {
            parent: Some(parent),
            generation: self.generation,
            function_root,
            ..Scope::default()
        });
        let result = run(self);
        self.scopes.pop();
        result
    }

    // A declaration cannot hide another local within the same function.
    // Explicit assignment can still reach the function's defining scope.
    fn find(&self, name: &str, local_only: bool) -> Option<usize> {
        let mut index = self.current();
        loop {
            let scope = &self.scopes[index];
            if scope.bindings.contains_key(name) {
                return Some(index);
            }
            if local_only && scope.function_root {
                return None;
            }
            index = scope.parent?;
        }
    }

    fn get(&self, name: &str) -> Option<Value<'a>> {
        let index = self.find(name, false)?;
        Some(self.scopes[index].bindings[name].0.clone())
    }

    fn assign(&mut self, name: &str, value: Value<'a>) -> Result<(), String> {
        let index = self
            .find(name, false)
            .ok_or_else(|| format!("'{name}' is not declared — use `make` first"))?;
        let (slot, annotation) = self.scopes[index].bindings.get_mut(name).unwrap();
        value
            .check_type(*annotation)
            .map_err(|e| format!("'{name}': {e}"))?;
        *slot = value;
        Ok(())
    }

    pub fn run(&mut self, program: &'a Program) -> Result<(), Diagnostic> {
        self.failure = None;
        self.exec_statements(&program.stmts)
            .map(|_| ())
            .map_err(|message| {
                Diagnostic::new(
                    "E3001",
                    self.failure.expect("error originates at an AST node"),
                    message,
                )
            })
    }

    fn exec(&mut self, stmt: &'a Stmt) -> Result<Signal<'a>, String> {
        if self.depth >= MAX_DEPTH {
            self.failure = Some(stmt.span);
            return Err("execution nesting limit exceeded".into());
        }
        self.depth += 1;
        let result = self.exec_inner(stmt);
        self.depth -= 1;
        if result.is_err() {
            self.failure.get_or_insert(stmt.span);
        }
        result
    }

    fn exec_inner(&mut self, stmt: &'a Stmt) -> Result<Signal<'a>, String> {
        match &stmt.kind {
            StmtKind::Make { name, init } => {
                if self.find(name, true).is_some() {
                    return Err(format!(
                        "'{name}' already declared. Use `{name} = ...` to update it"
                    ));
                }
                let val = self.eval(init)?;
                let index = self.current();
                self.scopes[index].bindings.insert(name, (val, None));
                Ok(Signal::Continue)
            }

            StmtKind::Show { args } => {
                let mut line = String::new();
                for arg in args {
                    use std::fmt::Write as _;
                    write!(line, "{}", self.eval(arg)?).expect("writing to a String cannot fail");
                }
                writeln!(std::io::stdout().lock(), "{line}")
                    .map_err(|err| format!("output failed: {err}"))?;
                Ok(Signal::Continue)
            }

            StmtKind::Return { value } => {
                let val = match value {
                    Some(expr) => self.eval(expr)?,
                    None => Value::Nil,
                };
                Ok(Signal::Return(val))
            }

            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                if self.eval(condition)?.is_truthy() {
                    self.exec_block(then_body)
                } else if let Some(else_stmts) = else_body {
                    self.exec_block(else_stmts)
                } else {
                    Ok(Signal::Continue)
                }
            }

            StmtKind::While { condition, body } => {
                while self.eval(condition)?.is_truthy() {
                    match self.exec_block(body)? {
                        Signal::Return(v) => return Ok(Signal::Return(v)),
                        Signal::Continue => {}
                    }
                }
                Ok(Signal::Continue)
            }

            StmtKind::For {
                init,
                condition,
                update,
                body,
            } => self.scoped(self.current(), false, |this| {
                match init.as_deref() {
                    Some(Stmt {
                        kind: StmtKind::Make { name, init },
                        ..
                    }) => {
                        let value = this.eval(init)?;
                        let index = this.current();
                        this.scopes[index].bindings.insert(name, (value, None));
                    }
                    Some(stmt) => {
                        this.exec(stmt)?;
                    }
                    None => {}
                }
                loop {
                    if let Some(cond) = condition {
                        if !this.eval(cond)?.is_truthy() {
                            break;
                        }
                    }
                    if let signal @ Signal::Return(_) = this.exec_block(body)? {
                        return Ok(signal);
                    }
                    if let Some(upd) = update {
                        this.eval(upd)?;
                    }
                }
                Ok(Signal::Continue)
            }),

            StmtKind::FuncDef {
                name,
                params,
                body,
                return_type,
            } => {
                let index = self.current();
                if self.find(name, true).is_some() {
                    return Err(format!("'{name}' already declared"));
                }
                let func = Value::Func {
                    params,
                    body,
                    return_type: *return_type,
                    defining_scope: ScopeId {
                        index,
                        generation: self.scopes[index].generation,
                    },
                };
                self.scopes[index].bindings.insert(name, (func, None));
                Ok(Signal::Continue)
            }

            StmtKind::Expression(expr) => {
                self.eval(expr)?;
                Ok(Signal::Continue)
            }
        }
    }

    fn exec_statements(&mut self, stmts: &'a [Stmt]) -> Result<Signal<'a>, String> {
        for stmt in stmts {
            if let signal @ Signal::Return(_) = self.exec(stmt)? {
                return Ok(signal);
            }
        }
        Ok(Signal::Continue)
    }

    fn exec_block(&mut self, stmts: &'a [Stmt]) -> Result<Signal<'a>, String> {
        self.scoped(self.current(), false, |this| this.exec_statements(stmts))
    }

    fn eval(&mut self, expr: &'a Expr) -> Result<Value<'a>, String> {
        if self.depth >= MAX_DEPTH {
            self.failure = Some(expr.span);
            return Err("execution nesting limit exceeded".into());
        }
        self.depth += 1;
        let result = self.eval_inner(expr);
        self.depth -= 1;
        if result.is_err() {
            self.failure.get_or_insert(expr.span);
        }
        result
    }

    fn eval_inner(&mut self, expr: &'a Expr) -> Result<Value<'a>, String> {
        match &expr.kind {
            ExprKind::Integer(n) => Ok(Value::Integer(*n)),
            ExprKind::Float(f) => Ok(Value::Float(*f)),
            ExprKind::StringLit(s) => Ok(Value::Str(Rc::from(s.as_str()))),
            ExprKind::Boolean(b) => Ok(Value::Bool(*b)),
            ExprKind::Nil => Ok(Value::Nil),

            ExprKind::Identifier(name) => self
                .get(name)
                .ok_or_else(|| format!("undefined variable '{}'", name)),

            ExprKind::Assignment { name, value } => {
                let val = self.eval(value)?;
                self.assign(name, val.clone())?;
                Ok(val)
            }

            ExprKind::BinaryOp { left, op, right } => {
                let lhs = self.eval(left)?;
                match op {
                    BinOp::LogicalAnd => {
                        if lhs.is_truthy() {
                            let rhs = self.eval(right)?;
                            Ok(Value::Bool(rhs.is_truthy()))
                        } else {
                            Ok(Value::Bool(false))
                        }
                    }
                    BinOp::LogicalOr => {
                        if lhs.is_truthy() {
                            Ok(Value::Bool(true))
                        } else {
                            let rhs = self.eval(right)?;
                            Ok(Value::Bool(rhs.is_truthy()))
                        }
                    }
                    _ => {
                        let rhs = self.eval(right)?;
                        apply_binop(&lhs, op, &rhs)
                    }
                }
            }

            ExprKind::UnaryOp { op, operand } => {
                let val = self.eval(operand)?;
                match op {
                    UnOp::Neg => match val {
                        Value::Integer(n) => checked(n.checked_neg()),
                        Value::Float(f) => Ok(Value::Float(-f)),
                        _ => Err(format!("unary `-` on non-numeric value: {val}")),
                    },
                    UnOp::Not => Ok(Value::Bool(!val.is_truthy())),
                }
            }

            ExprKind::Grouped(inner) => self.eval(inner),

            ExprKind::Call { callee, args } => self.call_function(callee, args),
        }
    }

    fn call_function(&mut self, callee: &str, args: &'a [Expr]) -> Result<Value<'a>, String> {
        let func = self
            .get(callee)
            .ok_or_else(|| format!("undefined function '{callee}'"))?;
        let Value::Func {
            params,
            body,
            return_type,
            defining_scope,
        } = func
        else {
            return Err(format!("'{callee}' is not a function"));
        };
        let parent = defining_scope.index;
        if self.scopes.get(parent).map(|scope| scope.generation) != Some(defining_scope.generation)
        {
            return Err(format!("defining scope of '{callee}' has expired"));
        }

        if args.len() != params.len() {
            return Err(format!(
                "'{}' expects {} arg(s), got {}",
                callee,
                params.len(),
                args.len()
            ));
        }

        let mut bindings = HashMap::with_capacity(params.len());
        for (param, arg) in params.iter().zip(args) {
            let value = self.eval(arg)?;
            value
                .check_type(param.annotation)
                .map_err(|e| format!("'{callee}' argument '{}': {e}", param.name))?;
            bindings.insert(param.name.as_str(), (value, param.annotation));
        }

        let signal = self.scoped(parent, true, |this| {
            let index = this.current();
            this.scopes[index].bindings = bindings;
            this.exec_statements(body)
        })?;
        let result = match signal {
            Signal::Return(value) => value,
            Signal::Continue => Value::Nil,
        };
        result
            .check_type(return_type)
            .map_err(|e| format!("'{callee}' return: {e}"))?;
        Ok(result)
    }
}

fn checked<'a>(value: Option<i64>) -> Result<Value<'a>, String> {
    value
        .map(Value::Integer)
        .ok_or_else(|| "integer overflow".into())
}

fn apply_binop<'a>(left: &Value<'a>, op: &BinOp, right: &Value<'a>) -> Result<Value<'a>, String> {
    match (left, op, right) {
        (Value::Integer(a), BinOp::Add, Value::Integer(b)) => checked(a.checked_add(*b)),
        (Value::Integer(a), BinOp::Sub, Value::Integer(b)) => checked(a.checked_sub(*b)),
        (Value::Integer(a), BinOp::Mul, Value::Integer(b)) => checked(a.checked_mul(*b)),
        (Value::Integer(_), BinOp::Div, Value::Integer(0)) => {
            Err("integer division by zero".into())
        }
        (Value::Integer(a), BinOp::Div, Value::Integer(b)) => checked(a.checked_div(*b)),
        (Value::Integer(_), BinOp::Mod, Value::Integer(0)) => Err("modulo by zero".into()),
        (Value::Integer(a), BinOp::Mod, Value::Integer(b)) => checked(a.checked_rem(*b)),

        (Value::Float(a), BinOp::Add, Value::Float(b)) => Ok(Value::Float(a + b)),
        (Value::Float(a), BinOp::Sub, Value::Float(b)) => Ok(Value::Float(a - b)),
        (Value::Float(a), BinOp::Mul, Value::Float(b)) => Ok(Value::Float(a * b)),
        (Value::Float(_), BinOp::Div, Value::Float(b)) if *b == 0.0 => {
            Err("float division by zero".into())
        }
        (Value::Float(a), BinOp::Div, Value::Float(b)) => Ok(Value::Float(a / b)),
        (Value::Float(a), BinOp::Mod, Value::Float(b)) if *b == 0.0 => Err("modulo by zero".into()),
        (Value::Float(a), BinOp::Mod, Value::Float(b)) => Ok(Value::Float(a % b)),

        (Value::Integer(a), BinOp::Add, Value::Float(b)) => Ok(Value::Float(*a as f64 + b)),
        (Value::Float(a), BinOp::Add, Value::Integer(b)) => Ok(Value::Float(a + *b as f64)),
        (Value::Integer(a), BinOp::Sub, Value::Float(b)) => Ok(Value::Float(*a as f64 - b)),
        (Value::Float(a), BinOp::Sub, Value::Integer(b)) => Ok(Value::Float(a - *b as f64)),
        (Value::Integer(a), BinOp::Mul, Value::Float(b)) => Ok(Value::Float(*a as f64 * b)),
        (Value::Float(a), BinOp::Mul, Value::Integer(b)) => Ok(Value::Float(a * *b as f64)),
        (Value::Integer(_), BinOp::Div, Value::Float(b)) if *b == 0.0 => {
            Err("division by zero".into())
        }
        (Value::Integer(a), BinOp::Div, Value::Float(b)) => Ok(Value::Float(*a as f64 / b)),
        (Value::Float(_), BinOp::Div, Value::Integer(0)) => Err("division by zero".into()),
        (Value::Float(a), BinOp::Div, Value::Integer(b)) => Ok(Value::Float(a / *b as f64)),
        (Value::Integer(a), BinOp::Mod, Value::Float(b)) if *b == 0.0 => {
            Err("modulo by zero".into())
        }
        (Value::Integer(a), BinOp::Mod, Value::Float(b)) => Ok(Value::Float(*a as f64 % b)),
        (Value::Float(a), BinOp::Mod, Value::Integer(b)) if *b == 0 => Err("modulo by zero".into()),
        (Value::Float(a), BinOp::Mod, Value::Integer(b)) => Ok(Value::Float(a % *b as f64)),

        (Value::Str(a), BinOp::Add, Value::Str(b)) => Ok(Value::Str(format!("{}{}", a, b).into())),

        (Value::Integer(a), BinOp::Lt, Value::Integer(b)) => Ok(Value::Bool(a < b)),
        (Value::Integer(a), BinOp::LtEq, Value::Integer(b)) => Ok(Value::Bool(a <= b)),
        (Value::Integer(a), BinOp::Gt, Value::Integer(b)) => Ok(Value::Bool(a > b)),
        (Value::Integer(a), BinOp::GtEq, Value::Integer(b)) => Ok(Value::Bool(a >= b)),

        (Value::Float(a), BinOp::Lt, Value::Float(b)) => Ok(Value::Bool(a < b)),
        (Value::Float(a), BinOp::LtEq, Value::Float(b)) => Ok(Value::Bool(a <= b)),
        (Value::Float(a), BinOp::Gt, Value::Float(b)) => Ok(Value::Bool(a > b)),
        (Value::Float(a), BinOp::GtEq, Value::Float(b)) => Ok(Value::Bool(a >= b)),

        (Value::Integer(a), BinOp::Lt, Value::Float(b)) => Ok(Value::Bool((*a as f64) < *b)),
        (Value::Integer(a), BinOp::LtEq, Value::Float(b)) => Ok(Value::Bool((*a as f64) <= *b)),
        (Value::Integer(a), BinOp::Gt, Value::Float(b)) => Ok(Value::Bool((*a as f64) > *b)),
        (Value::Integer(a), BinOp::GtEq, Value::Float(b)) => Ok(Value::Bool((*a as f64) >= *b)),
        (Value::Float(a), BinOp::Lt, Value::Integer(b)) => Ok(Value::Bool(*a < *b as f64)),
        (Value::Float(a), BinOp::LtEq, Value::Integer(b)) => Ok(Value::Bool(*a <= *b as f64)),
        (Value::Float(a), BinOp::Gt, Value::Integer(b)) => Ok(Value::Bool(*a > *b as f64)),
        (Value::Float(a), BinOp::GtEq, Value::Integer(b)) => Ok(Value::Bool(*a >= *b as f64)),

        (l, BinOp::Eq, r) => Ok(Value::Bool(l == r)),
        (l, BinOp::NotEq, r) => Ok(Value::Bool(l != r)),

        _ => Err(format!(
            "type error: cannot apply {:?} to {} and {}",
            op, left, right
        )),
    }
}
