use crate::ast::{
    BinOp, Expr, ExprKind, Parameter, Reference, Stmt, StmtKind, TypeAnnotation, UnOp,
};
use crate::diagnostic::{Diagnostic, Span};
use crate::resolver::ResolvedProgram;
use crate::types::NumericPlan;
use std::{io::Write, rc::Rc};
use tara::{format::Kind, number::Number};

// A call consumes at least a statement and an expression frame. Leave
// headroom for the Rust debug build on targets with a 1 MiB main stack.
const MAX_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq)]
enum Value<'a> {
    Integer(i64),
    Fixed(Number),
    Float(f64),
    Str(Rc<str>),
    Bool(bool),
    Char(char),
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
            (Some(TypeAnnotation::Fixed(k)), Self::Fixed(n)) if k == n.kind() => return Ok(()),
            (Some(TypeAnnotation::Fixed(k)), _) => k.numeric_name(),
            // The checker has already substituted these at each call.
            (Some(TypeAnnotation::Param(_) | TypeAnnotation::ArrayParam(_)), _)
            | (None, _)
            | (Some(TypeAnnotation::Int), Self::Integer(_))
            | (Some(TypeAnnotation::Float), Self::Float(_))
            | (Some(TypeAnnotation::Bool), Self::Bool(_))
            | (Some(TypeAnnotation::Char), Self::Char(_))
            | (Some(TypeAnnotation::Str), Self::Str(_))
            | (Some(TypeAnnotation::Void), Self::Nil) => return Ok(()),
            (Some(TypeAnnotation::Int), _) => "int",
            (Some(TypeAnnotation::Float), _) => "float",
            (Some(TypeAnnotation::Bool), _) => "bool",
            (Some(TypeAnnotation::Char), _) => "char",
            (
                Some(
                    TypeAnnotation::Enum(_) | TypeAnnotation::Sum(..) | TypeAnnotation::Template(_),
                ),
                _,
            ) => "enum",
            (Some(TypeAnnotation::Record(..)), _) => "struct",
            (Some(TypeAnnotation::Array(_)), _) => "Array",
            (Some(TypeAnnotation::Text), _) => "Text",
            (Some(TypeAnnotation::Str), _) => "String",
            (Some(TypeAnnotation::Json), _) => "Json",
            (Some(TypeAnnotation::Weak(_)), _) => "weak reference",
            (Some(TypeAnnotation::Object(_)), _) => "class",
            (Some(TypeAnnotation::Void), _) => "nil",
        };
        let actual = match self {
            Self::Fixed(n) => n.kind().numeric_name(),
            Self::Integer(_) => "int",
            Self::Float(_) => "float",
            Self::Bool(_) => "bool",
            Self::Char(_) => "char",
            Self::Str(_) => "String",
            Self::Nil => "nil",
            Self::Func { .. } => "function",
        };
        Err(format!("expected {expected}, got {actual}"))
    }
}

impl std::fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fixed(n) => write!(f, "{n}"),
            Self::Integer(n) => write!(f, "{n}"),
            Self::Float(n) => write!(f, "{n}"),
            Self::Char(ch) => write!(f, "{ch}"),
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
    bindings: Vec<(Value<'a>, Option<TypeAnnotation>)>,
}

pub struct Interpreter<'a> {
    numbers: NumericPlan,
    instance: usize,
    scopes: Vec<Scope<'a>>,
    generation: u64,
    depth: usize,
    failure: Option<Span>,
}

impl<'a> Interpreter<'a> {
    pub fn new(numbers: NumericPlan) -> Self {
        Self {
            numbers,
            instance: 0,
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
        run: impl FnOnce(&mut Self) -> Result<Signal<'a>, String>,
    ) -> Result<Signal<'a>, String> {
        self.generation += 1;
        self.scopes.push(Scope {
            parent: Some(parent),
            generation: self.generation,
            ..Scope::default()
        });
        let result = run(self);
        self.scopes.pop();
        result
    }

    fn frame(&self, name: &Reference) -> usize {
        let mut index = self.current();
        for _ in 0..name.depth {
            index = self.scopes[index].parent.expect("resolved lexical parent");
        }
        index
    }

    fn get(&self, name: &Reference) -> Value<'a> {
        self.scopes[self.frame(name)].bindings[name.slot as usize]
            .0
            .clone()
    }

    fn assign(&mut self, name: &Reference, value: Value<'a>) -> Result<(), String> {
        let index = self.frame(name);
        let (slot, annotation) = &mut self.scopes[index].bindings[name.slot as usize];
        value
            .check_type(*annotation)
            .map_err(|e| format!("'{}': {e}", name.text))?;
        *slot = value;
        Ok(())
    }

    pub fn run(&mut self, program: &'a ResolvedProgram) -> Result<(), Diagnostic> {
        self.failure = None;
        self.exec_statements(program.statements())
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
            StmtKind::Make { init, .. } => {
                let val = self.eval(init)?;
                let index = self.current();
                self.scopes[index].bindings.push((val, None));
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

            StmtKind::BaseInit { .. } | StmtKind::FieldSlot { .. } => {
                Err("class requires TVM".into())
            }
            StmtKind::Match { .. } => Err("match requires TVM".into()),
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                if self.boolean(condition)? {
                    self.exec_block(then_body)
                } else if let Some(else_stmts) = else_body {
                    self.exec_block(else_stmts)
                } else {
                    Ok(Signal::Continue)
                }
            }

            StmtKind::While { condition, body } => {
                while self.boolean(condition)? {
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
            } => self.scoped(self.current(), |this| {
                if let Some(stmt) = init {
                    this.exec(stmt)?;
                }
                loop {
                    if let Some(cond) = condition {
                        if !this.boolean(cond)? {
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
                params,
                body,
                return_type,
                ..
            } => {
                let index = self.current();
                let func = Value::Func {
                    params,
                    body,
                    return_type: *return_type,
                    defining_scope: ScopeId {
                        index,
                        generation: self.scopes[index].generation,
                    },
                };
                self.scopes[index].bindings.push((func, None));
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
        self.scoped(self.current(), |this| this.exec_statements(stmts))
    }

    fn boolean(&mut self, expr: &'a Expr) -> Result<bool, String> {
        match self.eval(expr)? {
            Value::Bool(b) => Ok(b),
            value => {
                self.failure = Some(expr.span);
                let hint = match value {
                    Value::Integer(_) | Value::Float(_) => "compare the number with zero",
                    Value::Str(_) => "compare the string with an explicit value",
                    _ => "use an explicit comparison",
                };
                Err(format!("expected bool, {hint}"))
            }
        }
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
        if let Some(&n) = self.numbers.literals.get(&(self.instance, expr.span.start)) {
            return Ok(Value::Fixed(n));
        }
        match &expr.kind {
            ExprKind::Try(_)
            | ExprKind::Propagate(_)
            | ExprKind::Case(..)
            | ExprKind::Variant(..) => Err("enums require TVM".into()),
            ExprKind::Wide(_) => Err("missing literal width".into()),
            ExprKind::Cast { target, operand } => {
                let n = match self.eval(operand)? {
                    Value::Fixed(n) => n,
                    Value::Integer(v) => Number::from_int(v),
                    Value::Float(v) => Number::float(v),
                    _ => return Err("expected number".into()),
                }
                .cast(*target)?;
                Ok(match target {
                    Kind::Int => Value::Integer(n.signed() as i64),
                    Kind::Float => Value::Float(n.real().unwrap()),
                    _ => Value::Fixed(n),
                })
            }
            ExprKind::Integer(n) => Ok(Value::Integer(*n)),
            ExprKind::Float(f) => Ok(Value::Float(*f)),
            ExprKind::Char(ch) => Ok(Value::Char(*ch)),
            ExprKind::StringLit(s) => Ok(Value::Str(Rc::from(s.as_str()))),
            ExprKind::Boolean(b) => Ok(Value::Bool(*b)),
            ExprKind::Nil => Ok(Value::Nil),

            ExprKind::Identifier(name) => Ok(self.get(name)),
            ExprKind::Assignment { name, value } => {
                let val = self.eval(value)?;
                self.assign(name, val.clone())?;
                Ok(val)
            }

            ExprKind::BinaryOp { left, op, right } => match op {
                BinOp::LogicalAnd => Ok(Value::Bool(self.boolean(left)? && self.boolean(right)?)),
                BinOp::LogicalOr => Ok(Value::Bool(self.boolean(left)? || self.boolean(right)?)),
                _ => {
                    let lhs = self.eval(left)?;
                    let rhs = self.eval(right)?;
                    apply_binop(&lhs, op, &rhs)
                }
            },
            ExprKind::UnaryOp { op, operand } => match op {
                UnOp::Neg => match self.eval(operand)? {
                    Value::Fixed(n) => Ok(Value::Fixed(n.negate()?)),
                    Value::Integer(n) => checked(n.checked_neg()),
                    Value::Float(f) => Ok(Value::Float(-f)),
                    val => Err(format!("unary `-` on non-numeric value: {val}")),
                },
                UnOp::Not => Ok(Value::Bool(!self.boolean(operand)?)),
            },

            ExprKind::Grouped(inner) => self.eval(inner),

            ExprKind::Construct(..) | ExprKind::Builtin { .. } => {
                Err("collections require TVM execution".into())
            }
            ExprKind::Call { callee, args, .. } => self.call_function(callee, args, expr.span),
        }
    }

    fn call_function(
        &mut self,
        callee: &Reference,
        args: &'a [Expr],
        span: Span,
    ) -> Result<Value<'a>, String> {
        let func = self.get(callee);
        let callee = &callee.text;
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

        let mut bindings = Vec::with_capacity(params.len());
        for (param, arg) in params.iter().zip(args) {
            let value = self.eval(arg)?;
            value
                .check_type(param.annotation)
                .map_err(|e| format!("'{callee}' argument '{}': {e}", param.name))?;
            bindings.push((value, param.annotation));
        }

        let caller = self.instance;
        if !self.numbers.literals.is_empty() {
            self.instance = *self
                .numbers
                .calls
                .get(&(caller, span.start))
                .ok_or("missing function instance")?;
        }
        let signal = self.scoped(parent, |this| {
            let index = this.current();
            this.scopes[index].bindings = bindings;
            this.exec_statements(body)
        });
        self.instance = caller;
        let result = match signal? {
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
        (Value::Fixed(x), op, Value::Fixed(y)) => match op {
            BinOp::Eq | BinOp::NotEq => {
                let same = if x.kind() == Kind::F32 && y.kind() == Kind::F32 {
                    x.real() == y.real()
                } else {
                    x == y
                };
                Ok(Value::Bool(same == (*op == BinOp::Eq)))
            }
            BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq => {
                Ok(Value::Bool(x.compare(op.fixed_code(), *y)))
            }
            _ => Ok(Value::Fixed(x.arithmetic(op.fixed_code(), *y)?)),
        },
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
