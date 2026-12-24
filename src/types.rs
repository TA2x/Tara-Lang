//! Static contracts over resolved lexical slots. Each function body is
//! checked at declaration and again for each distinct generic argument list.
mod generics;
pub mod ir;
mod sums;

use std::{collections::HashMap, fmt};
use tara::{format::Kind, number::Number};

use crate::{
    ast::{
        BinOp, Builtin, Expr, ExprKind, Parameter, Reference, Stmt, StmtKind, TypeAnnotation, UnOp,
    },
    diagnostic::{Diagnostic, Span},
    resolver::ResolvedProgram,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Ty {
    Sum(u16, bool),
    Enum(u16),
    Record(u16, bool),
    Object(u16),
    Weak(u16),
    Fixed(Kind),
    Int,
    Float,
    Bool,
    Str,
    Json,
    Char,
    Nil,
    Array(Kind),
    Text,
    Slice(Kind),
    TextSlice,
    MutSlice(Kind),
    Function(usize),
    Task(Kind),
    // Exists only while checking a generic definition without actual arguments.
    Unknown,
}

impl From<TypeAnnotation> for Ty {
    fn from(annotation: TypeAnnotation) -> Self {
        match annotation {
            TypeAnnotation::Template(_)
            | TypeAnnotation::Param(_)
            | TypeAnnotation::ArrayParam(_) => Ty::Unknown,
            TypeAnnotation::Sum(id, owned) => Ty::Sum(id, owned),
            TypeAnnotation::Enum(id) => Ty::Enum(id),
            TypeAnnotation::Weak(id) => Ty::Weak(id),
            TypeAnnotation::Object(id) => Ty::Object(id),
            TypeAnnotation::Record(id, unique) => Ty::Record(id, unique),
            TypeAnnotation::Fixed(k) => Ty::Fixed(k),
            TypeAnnotation::Array(k) => Ty::Array(k),
            TypeAnnotation::Int => Ty::Int,
            TypeAnnotation::Float => Ty::Float,
            TypeAnnotation::Bool => Ty::Bool,
            TypeAnnotation::Char => Ty::Char,
            TypeAnnotation::Text => Ty::Text,
            TypeAnnotation::Str => Ty::Str,
            TypeAnnotation::Json => Ty::Json,
            TypeAnnotation::Void => Ty::Nil,
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Ty::Sum(id, _) => return write!(f, "payload enum#{id}"),
            Ty::Enum(id) => return write!(f, "enum#{id}"),
            Ty::Weak(id) => return write!(f, "Weak<class#{id}>"),
            Ty::Object(id) => return write!(f, "class#{id}"),
            Ty::Record(id, _) => return write!(f, "struct#{id}"),
            Ty::Fixed(k) => k.numeric_name(),
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Bool => "bool",
            Ty::Char => "char",
            Ty::Str => "String",
            Ty::Json => "Json",
            Ty::Nil => "nil",
            Ty::Array(k) => return write!(f, "Array<{}>", Ty::element(*k)),
            Ty::Text => "Text",
            Ty::Slice(k) => return write!(f, "Slice<{}>", Ty::element(*k)),
            Ty::TextSlice => "TextSlice",
            Ty::MutSlice(k) => return write!(f, "MutSlice<{}>", Ty::element(*k)),
            Ty::Task(k) => return write!(f, "Task<{}>", Ty::from_task_result(*k)),
            Ty::Function(id) => return write!(f, "fn#{id}"),
            Ty::Unknown => "?",
        })
    }
}

impl Ty {
    fn numeric(kind: Kind) -> Ty {
        match kind {
            Kind::Int => Ty::Int,
            Kind::Float => Ty::Float,
            _ => Ty::Fixed(kind),
        }
    }
    fn element(k: Kind) -> Self {
        match k {
            Kind::Bool => Self::Bool,
            Kind::Char => Self::Char,
            _ => Self::numeric(k),
        }
    }
    fn element_kind(self) -> Option<Kind> {
        Some(match self {
            Self::Int => Kind::Int,
            Self::Float => Kind::Float,
            Self::Bool => Kind::Bool,
            Self::Char => Kind::Char,
            Self::Fixed(k) => k,
            _ => return None,
        })
    }
    fn spawned(self) -> Option<Self> {
        let kind = match self {
            Self::Unknown => return Some(Self::Unknown),
            Self::Nil => Kind::Nil,
            Self::Str => Kind::Str,
            Self::Json => Kind::Json,
            Self::Text => Kind::Text,
            Self::Array(k) => k.array()?,
            Self::Sum(id, false) => Kind::Sum(id),
            Self::Sum(id, true) => Kind::OwnedSum(id),
            _ => self.element_kind()?,
        };
        kind.task().map(|_| Self::Task(kind))
    }
    fn from_task_result(k: Kind) -> Self {
        match k {
            Kind::Nil => Self::Nil,
            Kind::Str => Self::Str,
            Kind::Json => Self::Json,
            Kind::Text => Self::Text,
            Kind::Sum(id) => Self::Sum(id, false),
            Kind::OwnedSum(id) => Self::Sum(id, true),
            _ => k
                .element()
                .map(Self::Array)
                .unwrap_or_else(|| Self::element(k)),
        }
    }
    fn can_negate(self) -> bool {
        matches!(self, Ty::Int | Ty::Float | Ty::Unknown)
            || matches!(self,Ty::Fixed(k) if !k.unsigned())
    }
    fn number(self) -> bool {
        matches!(self, Ty::Int | Ty::Float | Ty::Fixed(_))
    }

    fn needs_drop(self) -> bool {
        self.owned()
            || matches!(
                self,
                Self::Object(_) | Self::Weak(_) | Self::Sum(..) | Self::Function(_)
            )
    }

    fn owned(self) -> bool {
        matches!(
            self,
            Self::Task(_)
                | Self::Array(_)
                | Self::Text
                | Self::Record(_, true)
                | Self::Sum(_, true)
        )
    }
    fn view(self) -> bool {
        matches!(self, Self::Slice(_) | Self::TextSlice | Self::MutSlice(_))
    }
    fn collection(self) -> bool {
        self.owned() || self.view()
    }
}

fn builtin_type(op: Builtin, args: &[Ty], empty: Option<Kind>) -> Option<Ty> {
    use Ty::*;
    let int = |t: &Ty| matches!(t, Int | Unknown);
    let accepts = |k: Kind, x: Ty| x == Unknown || x == Ty::element(k);
    Some(match (op, args) {
        (Builtin::Await, [Task(k)]) => Ty::from_task_result(*k),
        (Builtin::Await, [Unknown]) => Unknown,
        (Builtin::Yield, []) => Nil,
        (Builtin::Sleep, [Int | Unknown]) => Nil,
        (Builtin::SumRange, [end]) if int(end) => Int,
        (Builtin::SumRange, [start, end]) if int(start) && int(end) => Int,
        (Builtin::Range, [end]) if int(end) => Array(Kind::Int),
        (Builtin::Range, [start, end]) if int(start) && int(end) => Array(Kind::Int),
        (Builtin::Contains, [Array(k) | Slice(k) | MutSlice(k), x]) if accepts(*k, *x) => Bool,
        (Builtin::Contains, [Unknown, _]) => Bool,
        (Builtin::Sum, [Array(k) | Slice(k) | MutSlice(k)]) if k.width().is_some() => {
            Ty::element(*k)
        }
        (Builtin::Sum, [Unknown]) => Unknown,
        (Builtin::Sort | Builtin::Reverse, [Array(_) | MutSlice(_) | Unknown]) => Nil,
        (Builtin::Weak, [Object(id)]) => Weak(*id),
        (Builtin::Alive, [Weak(_) | Unknown]) => Bool,
        (Builtin::Upgrade, [Weak(id)]) => Object(*id),
        (Builtin::Weak | Builtin::Upgrade, [Unknown]) => Unknown,
        (Builtin::Array, []) => Array(empty.unwrap_or(Kind::Int)),
        (Builtin::Array, [Unknown, ..]) => Unknown,
        (Builtin::Array, [first, rest @ ..]) => {
            let k = first.element_kind()?;
            if !rest.iter().all(|&t| accepts(k, t)) {
                return None;
            }
            Array(k)
        }
        (Builtin::Text, [Str | Unknown]) => Text,
        (Builtin::Move, [t @ (Array(_) | Text | Unknown)]) => *t,
        (Builtin::Clone, [Array(k) | Slice(k) | MutSlice(k)]) => Array(*k),
        (Builtin::Clone, [Text | TextSlice]) => Text,
        (Builtin::Clone, [Unknown]) => Unknown,
        (Builtin::Len, [t])
            if (t.collection() && !matches!(t, Task(_) | Record(..) | Sum(..)))
                || *t == Unknown =>
        {
            Int
        }
        (Builtin::Get, [Array(k) | Slice(k) | MutSlice(k), i]) if int(i) => Ty::element(*k),
        (Builtin::Get, [Unknown, i]) if int(i) => Unknown,
        (Builtin::Set, [Array(k) | MutSlice(k), i, x]) if int(i) && accepts(*k, *x) => Nil,
        (Builtin::Set, [Unknown, i, _]) if int(i) => Nil,
        (Builtin::Push, [Array(k), x]) if accepts(*k, *x) => Nil,
        (Builtin::Push, [Unknown, _] | [Text, Str | Unknown]) => Nil,
        (Builtin::View | Builtin::ViewMut, [source, range @ ..])
            if matches!(range.len(), 0 | 2) && range.iter().all(int) =>
        {
            match (op, source) {
                (Builtin::View, Array(k)) => Slice(*k),
                (Builtin::View, Text) => TextSlice,
                (Builtin::ViewMut, Array(k)) => MutSlice(*k),
                (_, Unknown) => Unknown,
                _ => return None,
            }
        }
        _ => return None,
    })
}

pub fn binary_result(op: &BinOp, left: Ty, right: Ty) -> Option<Ty> {
    use BinOp::*;
    use Ty::*;
    if matches!(left, Function(_)) || matches!(right, Function(_)) {
        return None;
    }
    if matches!(left, Weak(_) | Sum(..)) || matches!(right, Weak(_) | Sum(..)) {
        return None;
    }
    if matches!(left, Enum(_) | Object(_)) || matches!(right, Enum(_) | Object(_)) {
        return (matches!(op, Eq | NotEq)
            && (left == right || left == Unknown || right == Unknown))
            .then_some(Bool);
    }
    if matches!(left, Record(..))
        || matches!(right, Record(..))
        || left.collection()
        || right.collection()
    {
        return None;
    }
    if matches!(left, Fixed(_)) || matches!(right, Fixed(_)) {
        if matches!(op, Eq | NotEq) {
            return Some(Bool);
        }
        if left != right && left != Unknown && right != Unknown {
            return None;
        }
        return match op {
            Add | Sub | Mul | Div | Mod => Some(if left == Unknown { right } else { left }),
            Lt | LtEq | Gt | GtEq => Some(Bool),
            _ => None,
        };
    }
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

// A sign or parentheses must not hide a literal from type inference or
// range checks. Keep the original expression for evaluating integer negation.
fn literal_parts(mut expr: &Expr) -> (bool, &ExprKind) {
    let mut negative = false;
    loop {
        match &expr.kind {
            ExprKind::Grouped(inner) => expr = inner,
            ExprKind::UnaryOp {
                op: UnOp::Neg,
                operand,
            } => {
                negative = !negative;
                expr = operand;
            }
            kind => return (negative, kind),
        }
    }
}

fn is_literal(expr: &Expr) -> bool {
    matches!(
        literal_parts(expr).1,
        ExprKind::Integer(_) | ExprKind::Wide(_) | ExprKind::Float(_)
    )
}

fn fixed_literal(expr: &Expr, k: Kind) -> Option<Result<Number, &'static str>> {
    let (negative, mut inner) = match &expr.kind {
        ExprKind::UnaryOp {
            op: UnOp::Neg,
            operand,
        } => (true, operand.as_ref()),
        _ => (false, expr),
    };
    while let ExprKind::Grouped(group) = &inner.kind {
        inner = group;
    }
    match inner.kind {
        ExprKind::Integer(v) if k != Kind::F32 => Some(Number::integer(
            k,
            negative ^ (v < 0),
            v.unsigned_abs() as u128,
        )),
        ExprKind::Wide(v) if k != Kind::F32 => Some(Number::integer(k, negative, v)),
        ExprKind::Float(v) if k == Kind::F32 => {
            Some(Number::single(if negative { -v as f32 } else { v as f32 }))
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, PartialOrd, Ord)]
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
    native: Option<&'a str>,
    public: bool,
    name: &'a str,
    span: Span,
    parent: usize,
    generics: &'a [crate::ast::TypeParameter],
    params: &'a [Parameter],
    body: &'a [Stmt],
    result: Option<TypeAnnotation>,
}

#[derive(Clone, Copy)]
struct Context {
    class: Option<u16>,
    scope: usize,
    function: usize,
}

// A generic function can give the same literal a different width at each
// specialization. Both execution paths consume exactly these decisions.
#[derive(Default)]
pub struct NumericPlan {
    pub literals: HashMap<(usize, u32), Number>,
    pub calls: HashMap<(usize, u32), usize>,
}

struct Sum {
    family: crate::ast::Family,
    cases: Vec<Ty>,
}
impl Sum {
    fn ty(&self, id: u16) -> Ty {
        Ty::Sum(id, self.cases.iter().any(|t| t.owned()))
    }
}

#[derive(Default)]
pub struct Checked<'a> {
    sums: Vec<Sum>,
    packed: HashMap<(usize, u32), Ty>,
    enums: &'a [crate::ast::EnumDef],
    records: &'a [crate::ast::RecordDef],
    methods: HashMap<(u16, &'a str), usize>,
    scopes: Vec<Scope>,
    definitions: Vec<Definition<'a>>,
    remaining_work: usize,
    active_types: Vec<Ty>,
    instances: HashMap<(usize, Vec<Ty>), usize>,
    results: Vec<Option<Ty>>,
    // Per-specialization roots and lexical children preserve the resolver's
    // slot numbering without a second annotation on every AST expression.
    roots: Vec<usize>,
    children: HashMap<(usize, u32, bool), usize>,
    entry: &'a [Stmt],
    constants: HashMap<usize, &'a Expr>,
    depth: usize,
    // A zero-argument constructor has no register from which IR can infer a width.
    empty_arrays: HashMap<(usize, u32), Kind>,
    pub collections: bool,
    pub numbers: NumericPlan,
}

pub fn check(program: &ResolvedProgram) -> Result<Checked<'_>, Diagnostic> {
    check_with_budget(program, 1_000_000)
}

fn check_with_budget(
    program: &ResolvedProgram,
    remaining_work: usize,
) -> Result<Checked<'_>, Diagnostic> {
    let mut checker = Checked {
        remaining_work,
        sums: program
            .enums()
            .iter()
            .map(|def| Sum {
                family: def.family,
                cases: if def.payloads.iter().any(|t| t.parameter().is_some()) {
                    vec![]
                } else {
                    def.payloads.iter().copied().map(Ty::from).collect()
                },
            })
            .collect(),
        enums: program.enums(),
        records: program.records(),
        collections: !program.records().is_empty() || !program.enums().is_empty(),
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
            class: None,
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

    fn field(&self, ty: Ty, member: &str) -> Option<(usize, Ty)> {
        let (Ty::Record(id, _) | Ty::Object(id)) = ty else {
            return None;
        };
        self.records[id as usize]
            .fields
            .iter()
            .enumerate()
            .find(|(_, (name, _))| &**name == member)
            .map(|(i, (_, t))| (i, Ty::from(*t)))
    }

    fn binary(&self, op: &BinOp, lhs: Ty, rhs: Ty) -> Option<Ty> {
        if matches!(op, BinOp::Eq | BinOp::NotEq)
            && matches!((lhs, rhs), (Ty::Object(_), Ty::Object(_)))
        {
            return (self.accepts(lhs, rhs) || self.accepts(rhs, lhs)).then_some(Ty::Bool);
        }
        binary_result(op, lhs, rhs)
    }
    fn accepts(&self, expected: Ty, actual: Ty) -> bool {
        expected == actual
            || matches!((expected,actual),(Ty::Object(parent),Ty::Object(child))
            if self.records[child as usize].supers.binary_search(&parent).is_ok())
    }
    fn require(
        &self,
        expected: Ty,
        actual: Ty,
        span: Span,
        context: &str,
    ) -> Result<(), Diagnostic> {
        if self.accepts(expected, actual) || expected == Ty::Unknown || actual == Ty::Unknown {
            return Ok(());
        }
        let hint = if self.is_result(actual) && !self.is_result(expected) {
            ". Use try to pass the error on or catch it locally"
        } else if context == "return" && self.is_result(expected) && actual == Ty::Nil {
            ". Return a value or report an error on every path"
        } else {
            ""
        };
        Err(Diagnostic::new(
            "E4001",
            span,
            format!(
                "{context}: expected {}, got {}{hint}",
                self.describe(expected),
                self.describe(actual)
            ),
        ))
    }
    fn method(&self, id: u16, name: &str) -> Option<usize> {
        let mut current = Some(id);
        while let Some(i) = current {
            if let Some(&def) = self.methods.get(&(i, name)) {
                return Some(def);
            }
            current = self.records[i as usize].base;
        }
        self.records[id as usize]
            .supers
            .iter()
            .filter(|&&i| self.records[i as usize].is_trait)
            .find_map(|&i| self.methods.get(&(i, name)).copied())
    }

    fn visibility(
        &self,
        ctx: Context,
        base: Ty,
        member: &str,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let mut current = if let Ty::Object(id) = base {
            Some(id)
        } else {
            None
        };
        while let Some(id) = current {
            let def = &self.records[id as usize];
            current = def.base;
            if ctx.class != Some(id) && def.private.contains(member) {
                return Err(Diagnostic::new(
                    "E4301",
                    span,
                    format!("'{}.{member}' is private", def.name),
                ));
            }
        }
        Ok(())
    }

    fn reference_type(
        &mut self,
        ctx: Context,
        name: &Reference,
        span: Span,
    ) -> Result<Ty, Diagnostic> {
        let base = self.lookup(ctx.scope, name);
        if ctx.function != 0 && self.place(ctx.scope, name).scope < self.roots[ctx.function] {
            if base.collection() {
                return Err(Diagnostic::new(
                    "E4101",
                    span,
                    format!(
                        "cannot capture owner or view '{}'. Pass an owned value explicitly",
                        name.text
                    ),
                ));
            }
            self.collections = true;
        }
        let Some(member) = &name.member else {
            return Ok(base);
        };
        if base == Ty::Unknown {
            return Ok(base);
        }
        self.visibility(ctx, base, member, span)?;
        self.field(base, member).map(|(_, t)| t).ok_or_else(|| {
            Diagnostic::new(
                "E4201",
                span,
                format!("unknown field '{member}' on '{}'", name.text),
            )
        })
    }

    fn instantiate(
        &mut self,
        id: usize,
        args: Vec<Ty>,
        bindings: &[Ty],
        span: Span,
        caller: Option<usize>,
    ) -> Result<Ty, Diagnostic> {
        let def = self.definitions[id];
        let key = (id, args);
        let existing = self.instances.get(&key).copied();
        if let Some(caller) = caller {
            let target = existing.unwrap_or(self.results.len());
            self.numbers.calls.insert((caller, span.start), target);
        }
        if let Some(instance) = existing {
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
            class: if def.name.contains('.') {
                match def.params[0].annotation {
                    Some(TypeAnnotation::Object(id)) => Some(id),
                    _ => None,
                }
            } else if def.name.ends_with("#init") {
                match def.result {
                    Some(TypeAnnotation::Object(id) | TypeAnnotation::Record(id, _)) => Some(id),
                    _ => None,
                }
            } else {
                None
            },
        };
        self.scopes.push(Scope {
            parent: Some(def.parent),
            slots: key.1.clone(),
        });
        self.roots.push(ctx.scope);
        let outer_types = std::mem::replace(&mut self.active_types, bindings.to_vec());
        let result = def
            .result
            .map(|t| self.annotation(t, None, def.span))
            .transpose()?;
        self.results.push(result);
        self.instances.insert(key, ctx.function);
        let falls_through = self.statements(ctx, def.body)?;
        self.active_types = outer_types;
        if falls_through && def.native.is_none() {
            self.return_type(ctx, Ty::Nil, def.span)?;
        }
        let result = self.results[ctx.function].unwrap_or(Ty::Nil);
        self.results[ctx.function] = Some(result);
        Ok(result)
    }

    fn return_type(&mut self, ctx: Context, ty: Ty, span: Span) -> Result<(), Diagnostic> {
        if ty.view() {
            return Err(Diagnostic::new(
                "E4101",
                span,
                "a borrowed view cannot escape its function",
            ));
        }
        match self.results[ctx.function] {
            Some(expected) => self.require(expected, ty, span, "return"),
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

    fn match_arms(
        &mut self,
        ctx: Context,
        value: &'a Expr,
        arms: &'a [crate::ast::MatchArm],
    ) -> Result<bool, Diagnostic> {
        self.collections = true;
        let ty = self.expr(ctx, value)?;
        let finite = match ty {
            Ty::Sum(id, _) => Some(self.sums[id as usize].cases.len()),
            Ty::Enum(id) => Some(self.enums[id as usize].variants.len()),
            Ty::Bool => Some(2),
            Ty::Char | Ty::Str | Ty::Int | Ty::Unknown => None,
            Ty::Fixed(k) if k != Kind::F32 => None,
            _ => {
                return Err(Diagnostic::new(
                    "E4204",
                    value.span,
                    format!("cannot match {ty}"),
                ))
            }
        };
        // Pattern kinds are restricted by the parser. Normalize signed zero
        // so that -0 and 0 cannot appear as two distinct cases.
        let mut seen = std::collections::HashSet::new();
        let mut covered = false;
        let mut falls_through = false;
        for arm in arms {
            if covered {
                return Err(Diagnostic::new("E4204", arm.span, "unreachable match arm"));
            }
            if let Some(p) = &arm.pattern {
                if !matches!(p.kind, ExprKind::Case(..)) {
                    let actual = self.contextual(ctx, p, Some(ty))?;
                    require(ty, actual, p.span, "match pattern")?;
                }
                let key = match &p.kind {
                    ExprKind::Case(family, tag, binding) => {
                        match ty {
                            Ty::Unknown => {}
                            Ty::Sum(id, _) if self.sums[id as usize].family == *family => {
                                let unit = self.sums[id as usize].cases[*tag as usize] == Ty::Nil;
                                if unit == binding.is_some() {
                                    return Err(Diagnostic::new(
                                        "E4600",
                                        p.span,
                                        if *family == crate::ast::Family::Result && unit {
                                            "a void success has no value to bind. Use catch without as, or match Ok()"
                                        } else {
                                            "pattern payload does not match the variant"
                                        },
                                    ));
                                }
                            }
                            _ => {
                                return Err(Diagnostic::new(
                                    "E4204",
                                    p.span,
                                    if *family == crate::ast::Family::Result {
                                        "expected a Result value or a call to a function declared with throws"
                                    } else {
                                        "variant does not belong to the matched type"
                                    },
                                ))
                            }
                        }
                        tag.to_string()
                    }
                    ExprKind::Variant(_, v) => v.to_string(),
                    ExprKind::Boolean(v) => v.to_string(),
                    ExprKind::Char(v) => v.to_string(),
                    ExprKind::StringLit(v) => v.clone(),
                    ExprKind::Integer(v) => v.to_string(),
                    ExprKind::Wide(v) => v.to_string(),
                    ExprKind::UnaryOp { operand, .. } => match operand.kind {
                        ExprKind::Integer(0) => "0".to_owned(),
                        ExprKind::Integer(v) => format!("-{v}"),
                        ExprKind::Wide(v) => format!("-{v}"),
                        _ => unreachable!(),
                    },
                    _ => unreachable!(),
                };
                if !seen.insert(key) {
                    return Err(Diagnostic::new("E4204", p.span, "duplicate match pattern"));
                }
                covered = Some(seen.len()) == finite;
            } else {
                covered = true;
            }
            let inner = self.child(ctx, arm.span, false);
            if let Some((_, tag)) = arm.binding() {
                let payload = match ty {
                    Ty::Sum(id, _) => self.sums[id as usize].cases[tag as usize],
                    _ => Ty::Unknown,
                };
                self.scopes[inner.scope].slots.push(payload);
            }
            falls_through |= self.statements(inner, &arm.body)?;
        }
        if !covered && ty != Ty::Unknown {
            let message = if let Ty::Enum(id) = ty {
                let def = &self.enums[id as usize];
                let missing = def
                    .variants
                    .iter()
                    .find(|v| !seen.contains(v.as_ref()))
                    .unwrap();
                format!("non-exhaustive match. Add {}.{missing} or _", def.name)
            } else {
                "non-exhaustive match. Add the missing case or _".into()
            };
            return Err(Diagnostic::new("E4204", value.span, message));
        }
        Ok(falls_through)
    }

    // A limit on the number of instances alone lets a large body be
    // replicated thousands of times. Bound the work before lowering to IR.
    fn charge(&mut self, ctx: Context, span: Span) -> Result<(), Diagnostic> {
        if ctx.function != 0 {
            self.remaining_work = self.remaining_work.checked_sub(1).ok_or_else(||
                Diagnostic::new("E4005", span, "specialization work limit exceeded. Reduce the body or use fewer type combinations"))?;
        }
        Ok(())
    }

    fn statement(&mut self, ctx: Context, stmt: &'a Stmt) -> Result<bool, Diagnostic> {
        self.charge(ctx, stmt.span)?;
        match &stmt.kind {
            StmtKind::BaseInit {
                base,
                params,
                args,
                body,
            } => {
                let mut inner = self.child(ctx, stmt.span, false);
                inner.class = Some(*base);
                for (p, arg) in params.iter().zip(args) {
                    let ty = Ty::from(p.annotation.unwrap());
                    let actual = self.contextual(ctx, arg, Some(ty))?;
                    self.require(ty, actual, arg.span, "super")?;
                    self.scopes[inner.scope].slots.push(ty);
                }
                self.statements(inner, body)?;
            }
            StmtKind::FieldSlot { ty, .. } => self.scopes[ctx.scope].slots.push(Ty::from(*ty)),
            StmtKind::Make {
                name,
                init,
                annotation,
                constant,
            } => {
                let hint = annotation
                    .map(|t| self.annotation(t, None, stmt.span))
                    .transpose()?;
                let actual = self.contextual(ctx, init, hint)?;
                let ty = hint.unwrap_or(actual);
                self.require(ty, actual, init.span, name)?;
                if *constant && ctx.scope == 0 && crate::parser::literal(init) {
                    self.constants.insert(self.scopes[0].slots.len(), init);
                }
                if *constant && ty.collection() {
                    return Err(Diagnostic::new(
                        "E4001",
                        stmt.span,
                        "const requires a scalar value. Use make for collections",
                    ));
                }
                if ty.view() && init.variable().is_some() {
                    return Err(Diagnostic::new(
                        "E4101",
                        init.span,
                        "cannot copy a view. Borrow the owner or clone the slice",
                    ));
                }
                self.scopes[ctx.scope].slots.push(ty);
            }
            StmtKind::Show { args } => {
                for arg in args {
                    let ty = self.expr(ctx, arg)?;
                    if matches!(ty, Ty::Task(_)) {
                        return Err(Diagnostic::new(
                            "E4801",
                            arg.span,
                            "await the task before showing its result",
                        ));
                    }
                    if self.is_result(ty) {
                        return Err(Diagnostic::new("E4201",arg.span,"handle the Result first with try and catch, then show the success value or error"));
                    }
                    if matches!(
                        ty,
                        Ty::Record(..) | Ty::Object(_) | Ty::Weak(_) | Ty::Sum(..)
                    ) {
                        return Err(Diagnostic::new("E4201", arg.span, "show individual fields"));
                    }
                }
            }
            StmtKind::Return { value } => {
                let ty = match value {
                    Some(v) => self.contextual(ctx, v, self.results[ctx.function])?,
                    None => Ty::Nil,
                };
                self.return_type(ctx, ty, stmt.span)?;
                return Ok(false);
            }
            StmtKind::Match { value, arms } => return self.match_arms(ctx, value, arms),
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
                native,
                generics,
                public,
                name,
                params,
                body,
                return_type,
            } => {
                let id = self.definitions.len();
                if let Some((_, method)) = name.split_once('.') {
                    let Some(
                        TypeAnnotation::Record(receiver, _) | TypeAnnotation::Object(receiver),
                    ) = params[0].annotation
                    else {
                        unreachable!()
                    };
                    self.methods.insert((receiver, method), id);
                }
                self.scopes[ctx.scope].slots.push(Ty::Function(id));
                self.collections |= native.is_some() || ctx.scope != 0;
                self.definitions.push(Definition {
                    native: native.as_deref(),
                    generics,
                    public: *public,
                    name,
                    params,
                    body,
                    parent: ctx.scope,
                    span: stmt.span,
                    result: *return_type,
                });
                let args = params
                    .iter()
                    .map(|p| p.annotation.map_or(Ty::Unknown, Ty::from))
                    .collect();
                self.instantiate(
                    id,
                    args,
                    &[Ty::Unknown; crate::ast::MAX_TYPE_PARAMS][..generics.len()],
                    stmt.span,
                    None,
                )?;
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
        self.contextual(ctx, expr, None)
    }

    fn contextual(
        &mut self,
        ctx: Context,
        expr: &Expr,
        hint: Option<Ty>,
    ) -> Result<Ty, Diagnostic> {
        self.charge(ctx, expr.span)?;
        if self.depth >= 128 {
            return Err(Diagnostic::new(
                "E4005",
                expr.span,
                "type checking depth limit exceeded",
            ));
        }
        self.depth += 1;
        let ty = self.expr_inner(ctx, expr, hint);
        self.depth -= 1;
        ty
    }

    fn expr_inner(
        &mut self,
        ctx: Context,
        expr: &Expr,
        hint: Option<Ty>,
    ) -> Result<Ty, Diagnostic> {
        if let Some(Ty::Fixed(k)) = hint {
            if let Some(value) = fixed_literal(expr, k) {
                let n = value.map_err(|_| {
                    Diagnostic::new(
                        "E4006",
                        expr.span,
                        format!("literal out of range for {}", k.numeric_name()),
                    )
                })?;
                self.numbers
                    .literals
                    .insert((ctx.function, expr.span.start), n);
                return Ok(Ty::Fixed(k));
            }
        }
        match &expr.kind {
            ExprKind::Integer(_) => Ok(Ty::Int),
            ExprKind::Try(value) | ExprKind::Propagate(value) => {
                self.collections = true;
                let ty = self.expr(ctx, value)?;
                self.propagation(
                    ty,
                    self.results[ctx.function],
                    expr.span,
                    matches!(expr.kind, ExprKind::Try(_)),
                )
            }
            ExprKind::Case(family, tag, value) => {
                self.collections = true;
                let ty = self.case_type(ctx, *family, *tag, value.as_deref(), hint, expr.span)?;
                self.packed.insert((ctx.function, expr.span.start), ty);
                Ok(ty)
            }
            ExprKind::Variant(id, _) => Ok(Ty::Enum(*id)),
            ExprKind::Wide(_) => Err(Diagnostic::new(
                "E1001",
                expr.span,
                "integer literal out of range for int64. Specify a wider type",
            )),
            ExprKind::Cast { target, operand } => {
                let to = Ty::numeric(*target);
                let from = self.contextual(ctx, operand, Some(to))?;
                if !from.number() && from != Ty::Unknown {
                    return Err(Diagnostic::new(
                        "E4001",
                        expr.span,
                        format!("cannot convert {from} to {to}"),
                    ));
                }
                if let (negative, ExprKind::Float(v)) = literal_parts(operand) {
                    Number::float(if negative { -*v } else { *v })
                        .cast(*target)
                        .map_err(|err| Diagnostic::new("E4006", operand.span, err))?;
                }
                Ok(to)
            }
            ExprKind::Float(_) => Ok(Ty::Float),
            ExprKind::Boolean(_) => Ok(Ty::Bool),
            ExprKind::Char(_) => Ok(Ty::Char),
            ExprKind::StringLit(_) => Ok(Ty::Str),
            ExprKind::Nil => Ok(Ty::Nil),
            ExprKind::Construct(id, args) => {
                let def = &self.records[*id as usize];
                if args.len() != def.fields.len() {
                    return Err(Diagnostic::new(
                        "E4200",
                        expr.span,
                        format!(
                            "'{}' expects {} field(s), got {}",
                            def.name,
                            def.fields.len(),
                            args.len()
                        ),
                    ));
                }
                for (arg, (name, annotation)) in args.iter().zip(&def.fields) {
                    let ty = Ty::from(*annotation);
                    let actual = self.contextual(ctx, arg, Some(ty))?;
                    require(ty, actual, arg.span, name)?;
                }
                Ok(Ty::from(def.construction(*id)))
            }
            ExprKind::Identifier(name) => {
                let ty = self.reference_type(ctx, name, expr.span)?;
                self.collections |= matches!(ty, Ty::Function(_));
                Ok(ty)
            }
            ExprKind::Assignment { name, value } => {
                let expected = self.reference_type(ctx, name, expr.span)?;
                let actual = self.contextual(ctx, value, Some(expected))?;
                if expected.view() || actual.view() {
                    return Err(Diagnostic::new(
                        "E4101",
                        expr.span,
                        "cannot reassign a view",
                    ));
                }
                self.require(expected, actual, expr.span, &name.text)?;
                Ok(if actual.owned() || name.member.is_some() {
                    Ty::Nil
                } else {
                    actual
                })
            }
            ExprKind::Grouped(inner) => self.contextual(ctx, inner, hint),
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
                let ty = self.contextual(ctx, operand, hint)?;
                if ty.can_negate() {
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
                // Literal operands adopt a typed neighbour's width. Only
                // the checking order changes, never the evaluation order.
                let (lhs, rhs) = if is_literal(left) && !is_literal(right) {
                    let rhs = self.contextual(ctx, right, hint)?;
                    (self.contextual(ctx, left, Some(rhs))?, rhs)
                } else {
                    let lhs = self.contextual(ctx, left, hint)?;
                    (lhs, self.contextual(ctx, right, Some(lhs))?)
                };
                self.binary(op, lhs, rhs).ok_or_else(|| {
                    Diagnostic::new(
                        "E4001",
                        expr.span,
                        if self.is_result(lhs) || self.is_result(rhs) {
                            "handle the Result with try or catch before using its value in an expression".to_string()
                        } else {format!("cannot apply {op:?} to {lhs} and {rhs}")},
                    )
                })
            }
            ExprKind::Builtin { op, args } => {
                self.collections = true;
                if *op == Builtin::Spawn {
                    let [call] = args.as_slice() else {
                        return Err(Diagnostic::new(
                            "E4801",
                            expr.span,
                            "spawn expects one function call",
                        ));
                    };
                    if !matches!(&call.kind,ExprKind::Call {callee,..} if callee.member.is_none()) {
                        return Err(Diagnostic::new(
                            "E4801",
                            call.span,
                            "spawn expects a function call such as spawn compute(data)",
                        ));
                    }
                    let result = self.expr(ctx, call)?;
                    return result.spawned().ok_or_else(|| {
                        Diagnostic::new(
                            "E4801",
                            call.span,
                            format!("cannot return {result} from a task. Return independent data"),
                        )
                    });
                }
                if op.needs_place() && args.first().and_then(|arg| op.source(arg)).is_none() {
                    return Err(Diagnostic::new(
                        "E4100",
                        expr.span,
                        format!("{op:?} expects a named collection as its first argument"),
                    ));
                }
                let mut types = Vec::with_capacity(args.len());
                let mut element = match (op, hint) {
                    (Builtin::Array, Some(Ty::Array(k))) => Some(k),
                    _ => None,
                };
                // Resolve in source order. Only elements adopt a width.
                // Index and range operands always retain their int64 contract.
                for (i, arg) in args.iter().enumerate() {
                    let target = match (op, i, types.first()) {
                        (Builtin::Array, ..) => element,
                        (
                            Builtin::Contains,
                            1,
                            Some(Ty::Array(k) | Ty::Slice(k) | Ty::MutSlice(k)),
                        )
                        | (Builtin::Set, 2, Some(Ty::Array(k) | Ty::MutSlice(k)))
                        | (Builtin::Push, 1, Some(Ty::Array(k))) => Some(*k),
                        _ => None,
                    };
                    let ty = self.contextual(ctx, arg, target.map(Ty::element))?;
                    if let Some(k) = target {
                        if ty != Ty::Unknown && ty != Ty::element(k) {
                            return Err(Diagnostic::new(
                                "E4100",
                                arg.span,
                                format!("expected array element {}, got {ty}", Ty::element(k)),
                            ));
                        }
                    }
                    if *op == Builtin::Array && i == 0 && element.is_none() {
                        element = ty.element_kind();
                    }
                    types.push(ty);
                }
                if *op == Builtin::Array && args.is_empty() {
                    if let Some(k) = element {
                        self.empty_arrays.insert((ctx.function, expr.span.start), k);
                    }
                }
                builtin_type(*op, &types, element).ok_or_else(|| {
                    if *op == Builtin::Sleep {
                        return Diagnostic::new(
                            "E4801",
                            expr.span,
                            "sleep expects an int duration in milliseconds",
                        );
                    }
                    if matches!(op, Builtin::Yield | Builtin::Await) {
                        return Diagnostic::new(
                            "E4801",
                            expr.span,
                            if *op == Builtin::Await {
                                "await expects a task returned by spawn"
                            } else {
                                "yield() takes no arguments"
                            },
                        );
                    }
                    Diagnostic::new(
                        "E4100",
                        expr.span,
                        format!("invalid collection operation {op:?} on {types:?}"),
                    )
                })
            }
            ExprKind::Call {
                callee,
                args,
                type_args,
            } => {
                let receiver = self.lookup(ctx.scope, callee);
                let target = if let Some(method) = &callee.member {
                    self.visibility(ctx, receiver, method, expr.span)?;
                    if let Ty::Object(id) = receiver {
                        if let Some(spec) = crate::ast::RecordDef::method(self.records, id, method)
                            .filter(|s| s.dynamic)
                        {
                            if !type_args.is_empty() {
                                return Err(Diagnostic::new(
                                    "E4501",
                                    expr.span,
                                    "virtual methods do not take type arguments",
                                ));
                            }
                            if spec.params.len() != args.len() {
                                return Err(Diagnostic::new(
                                    "E4002",
                                    expr.span,
                                    format!("'{method}' expects {} argument(s)", spec.params.len()),
                                ));
                            }
                            for (arg, param) in args.iter().zip(&spec.params) {
                                let ty = Ty::from(param.unwrap());
                                let actual = self.contextual(ctx, arg, Some(ty))?;
                                self.require(ty, actual, arg.span, method)?;
                            }
                            return Ok(Ty::from(spec.result.unwrap()));
                        }
                    }
                    match receiver {
                        Ty::Unknown => Ty::Unknown,
                        Ty::Record(id, _) | Ty::Object(id) => {
                            Ty::Function(self.method(id, method).ok_or_else(|| {
                                Diagnostic::new(
                                    "E4202",
                                    expr.span,
                                    format!(
                                        "unknown method '{method}' on '{}'",
                                        self.records[id as usize].name
                                    ),
                                )
                            })?)
                        }
                        _ => {
                            return Err(Diagnostic::new(
                                "E4202",
                                expr.span,
                                "expected a struct or class receiver",
                            ))
                        }
                    }
                } else {
                    receiver
                };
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
                        if callee.text.starts_with("#source") {
                            "for-in expects an iterator. Use Iter.From for an integer array or Iter.Range for a range".into()
                        } else {
                            format!("'{}' is not a function", callee.text)
                        },
                    ));
                };
                let def = self.definitions[id];
                let offset = usize::from(callee.member.is_some());
                let params = &def.params[offset..];
                if args.len() != params.len() {
                    return Err(Diagnostic::new(
                        "E4002",
                        expr.span,
                        format!(
                            "'{}' expects {} arg(s), got {}",
                            if offset == 0 {
                                callee.text.trim_end_matches("#init")
                            } else {
                                callee.member.as_deref().unwrap_or(&callee.text)
                            },
                            params.len(),
                            args.len()
                        ),
                    )
                    .related(def.span));
                }
                if !type_args.is_empty() && type_args.len() != def.generics.len() {
                    return Err(Diagnostic::new(
                        "E4501",
                        expr.span,
                        format!(
                            "'{}' expects {} type argument(s), got {}",
                            def.name,
                            def.generics.len(),
                            type_args.len()
                        ),
                    )
                    .related(def.span));
                }
                if !def.generics.is_empty() {
                    return self.generic_call(ctx, id, args, type_args, expr.span);
                }
                let mut types = Vec::with_capacity(def.params.len());
                if offset != 0 {
                    types.push(Ty::from(def.params[0].annotation.unwrap()));
                }
                for (param, arg) in params.iter().zip(args) {
                    let actual = self.contextual(ctx, arg, param.annotation.map(Ty::from))?;
                    if actual.view() {
                        return Err(Diagnostic::new("E4101",arg.span,"cannot pass a view across a function boundary. Use clone for an owned copy"));
                    }
                    if let Some(annotation) = param.annotation {
                        self.require(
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
                self.instantiate(id, types, &[], expr.span, Some(ctx.function))
            }
        }
    }
}

impl Checked<'_> {
    pub fn external_packages(&self) -> impl Iterator<Item = &str> {
        self.definitions
            .iter()
            .filter_map(|d| d.native)
            .filter(|name| !name.starts_with('@'))
    }
    pub fn has_native(&self) -> bool {
        self.definitions.iter().any(|d| d.native.is_some())
    }
}
