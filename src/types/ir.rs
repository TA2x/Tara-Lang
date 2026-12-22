//! Typed, register-based control flow. Locals live in lexical slots and
//! temporaries are single-assignment registers. Only concrete instances
//! reached from declarations or calls in emitted code are materialized.
mod dump;
mod emit;
mod link;
pub use emit::bytecode;
mod validate;

use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Reg = usize;
type BlockId = usize;
type Module<'a> = BTreeMap<usize, Function<'a>>;

struct Function<'a> {
    definition: Option<usize>,
    root: usize,
    parameters: Vec<Ty>,
    result: Ty,
    bindings: BTreeSet<(usize, usize)>,
    registers: Vec<Ty>,
    blocks: Vec<Block<'a>>,
}

#[derive(Default)]
struct Block<'a> {
    // Short-circuit joins take one Boolean argument. Ordinary edges take none.
    parameter: Option<Reg>,
    instructions: Vec<Instruction<'a>>,
    end: Option<End>,
}

enum Instruction<'a> {
    Let(Reg, Op<'a>),
    Store(Place, Reg),
    Release(Place),
    Discard(Reg),
    Show(Vec<Reg>, Span),
}

enum Op<'a> {
    Native(&'a str, &'a str),
    Pack(u16, Option<Reg>),
    IsCase(Reg, u16),
    Unpack(Reg, u16),
    Virtual(u16, &'a str, Vec<Reg>),
    Construct(u16, Vec<Reg>),
    Field(Place, usize, Span),
    Update(Place, usize, Reg, Span),
    Constant(&'a ExprKind),
    Fixed(Number),
    Cast(Kind, Reg),
    Load(Place),
    Take(Place, Span),
    Access(Place),
    Builtin(Builtin, Vec<Reg>, Option<usize>, Span),
    Closure(usize),
    Unary(&'a UnOp, Reg),
    Binary(&'a BinOp, Reg, Reg),
    Call {
        spawn: Option<Span>,
        target: usize,
        callee: Reg,
        args: Vec<Reg>,
    },
}

#[derive(Clone, Copy)]
struct Edge {
    target: BlockId,
    argument: Option<Reg>,
}

impl Edge {
    fn to(target: BlockId) -> Self {
        Self {
            target,
            argument: None,
        }
    }
}

enum End {
    Jump(Edge),
    Branch(Reg, Edge, Edge),
    Return(Option<Reg>),
}

struct Builder<'p, 'a> {
    plan: &'p Checked<'a>,
    pending: &'p mut BTreeSet<(usize, usize)>,
    function: Function<'a>,
    at: BlockId,
    instance: usize,
}

pub fn verify(
    plan: &Checked<'_>,
    dump: bool,
    sources: &crate::project::Sources,
) -> Result<(), String> {
    let module = compile(plan).map_err(|err| format!("E5001 internal IR error: {err}"))?;
    if plan.collections {
        // Use the same flow analysis for source and untrusted bytecode.
        emit::translate(plan, &module, sources)?;
    }
    if dump {
        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
        dump::write(plan, &module, &mut out).map_err(|err| format!("could not write IR: {err}"))?;
    }
    Ok(())
}

fn compile<'a>(plan: &Checked<'a>) -> Result<Module<'a>, String> {
    let mut module = Module::new();
    let mut pending = BTreeSet::new();
    let entry = Builder::lower(plan, &mut pending, 0, None, plan.entry)?;
    module.insert(0, entry);
    while let Some((index, definition)) = pending.pop_first() {
        if module.contains_key(&index) {
            continue;
        }
        let body = plan.definitions[definition].body;
        let f = Builder::lower(plan, &mut pending, index, Some(definition), body)?;
        module.insert(index, f);
    }
    validate::module(plan, &module)?;
    Ok(module)
}

impl<'p, 'a> Builder<'p, 'a> {
    fn lower(
        plan: &'p Checked<'a>,
        pending: &'p mut BTreeSet<(usize, usize)>,
        index: usize,
        definition: Option<usize>,
        body: &'a [Stmt],
    ) -> Result<Function<'a>, String> {
        let root = plan.roots[index];
        let count = definition.map_or(0, |id| plan.definitions[id].params.len());
        let function = Function {
            definition,
            root,
            parameters: plan.scopes[root].slots[..count].to_vec(),
            result: plan.results[index].ok_or("unresolved result")?,
            bindings: BTreeSet::new(),
            registers: Vec::new(),
            blocks: vec![Block::default()],
        };
        let mut builder = Self {
            plan,
            pending,
            function,
            at: 0,
            instance: index,
        };
        if let Some(def) = definition.map(|i| plan.definitions[i]) {
            if let Some(package) = def.native {
                let name = def.name.rsplit("::").next().unwrap();
                let r = builder.emit(Op::Native(package, name), builder.function.result);
                builder.finish(End::Return(Some(r)));
                return Ok(builder.function);
            }
        }
        builder.statements(root, body, count)?;
        if builder.open() {
            builder.finish(End::Return(None));
        }
        Ok(builder.function)
    }

    fn open(&self) -> bool {
        self.function.blocks[self.at].end.is_none()
    }
    fn finish(&mut self, end: End) {
        debug_assert!(self.open());
        self.function.blocks[self.at].end = Some(end);
    }
    fn new_block(&mut self) -> BlockId {
        let id = self.function.blocks.len();
        self.function.blocks.push(Block::default());
        id
    }
    fn bind(&mut self, place: Place, r: Reg) {
        self.function
            .bindings
            .insert((self.at, self.function.blocks[self.at].instructions.len()));
        self.instruction(Instruction::Store(place, r));
    }
    fn instruction(&mut self, inst: Instruction<'a>) {
        self.function.blocks[self.at].instructions.push(inst);
    }
    fn register(&mut self, ty: Ty) -> Reg {
        let r = self.function.registers.len();
        self.function.registers.push(ty);
        r
    }
    fn emit(&mut self, op: Op<'a>, ty: Ty) -> Reg {
        let r = self.register(ty);
        self.instruction(Instruction::Let(r, op));
        r
    }
    fn ty(&self, r: Reg) -> Ty {
        self.function.registers[r]
    }
    fn load(&mut self, scope: usize, reference: &Reference, span: Span) -> Reg {
        let place = self.plan.place(scope, reference);
        let ty = self.plan.lookup(scope, reference);
        if let Some(member) = &reference.member {
            let (field, ty) = self.plan.field(ty, member).expect("checked field");
            return self.emit(Op::Field(place, field, span), ty);
        }
        let op = if ty.owned() {
            Op::Take(place, span)
        } else if ty.view() {
            Op::Access(place)
        } else {
            Op::Load(place)
        };
        self.emit(op, ty)
    }
    // Use the checker's decision directly. Reconstructing a signature
    // from registers would lose explicit upcasts and allocate per call site.
    fn call_target(&mut self, def: usize, span: Span) -> Result<usize, String> {
        let &id = self
            .plan
            .numbers
            .calls
            .get(&(self.instance, span.start))
            .ok_or("missing checked call")?;
        self.pending.insert((id, def));
        Ok(id)
    }

    fn specialize(&mut self, def: usize, args: Vec<Ty>) -> Result<usize, String> {
        let id = *self
            .plan
            .instances
            .get(&(def, args))
            .ok_or("missing checked instance")?;
        self.pending.insert((id, def));
        Ok(id)
    }

    fn release(&mut self, scope: usize) {
        if self.open() {
            for (slot, ty) in self.plan.scopes[scope].slots.iter().enumerate().rev() {
                if scope == self.function.root
                    && slot == 0
                    && self
                        .function
                        .definition
                        .is_some_and(|d| self.plan.definitions[d].name.contains('.'))
                {
                    continue;
                }
                if ty.needs_drop() {
                    self.instruction(Instruction::Release(Place { scope, slot }));
                }
            }
        }
    }

    fn discard(&mut self, r: Reg) {
        if self.ty(r).owned() {
            self.instruction(Instruction::Discard(r));
        }
    }

    fn statements(&mut self, scope: usize, body: &'a [Stmt], slot: usize) -> Result<(), String> {
        self.body(scope, body, slot)?;
        self.release(scope);
        Ok(())
    }

    fn body(&mut self, scope: usize, body: &'a [Stmt], mut slot: usize) -> Result<(), String> {
        for stmt in body {
            if !self.open() {
                break;
            }
            let place = Place { scope, slot };
            match &stmt.kind {
                StmtKind::BaseInit { args, body, .. } => {
                    let inner = self.plan.children[&(scope, stmt.span.start, false)];
                    for (slot, arg) in args.iter().enumerate() {
                        let r = self.expr(scope, arg)?;
                        self.bind(Place { scope: inner, slot }, r);
                    }
                    self.statements(inner, body, args.len())?;
                }
                StmtKind::FieldSlot { .. } => slot += 1,
                StmtKind::Make { init, .. } => {
                    if scope == 0 && self.plan.constants.contains_key(&slot) {
                        slot += 1;
                        continue;
                    }
                    let value = self.expr(scope, init)?;
                    self.bind(place, value);
                    slot += 1;
                }
                StmtKind::FuncDef {
                    params, generics, ..
                } => {
                    let Ty::Function(def) = self.plan.scopes[scope].slots[slot] else {
                        return Err("expected function slot".into());
                    };
                    let f = self.emit(Op::Closure(def), Ty::Function(def));
                    self.bind(place, f);
                    slot += 1;
                    if !generics.is_empty() {
                        continue;
                    }
                    if let Some(args) = params
                        .iter()
                        .map(|p| p.annotation.map(Ty::from))
                        .collect::<Option<Vec<_>>>()
                    {
                        self.specialize(def, args)?;
                    }
                }
                StmtKind::Expression(e) => {
                    let r = self.expr(scope, e)?;
                    self.discard(r);
                }
                StmtKind::Show { args } => {
                    let mut values = Vec::with_capacity(args.len());
                    let mut temps = vec![];
                    for arg in args {
                        // Keep an implicit read loan alive across later arguments.
                        let value = if let Some(name) = arg
                            .variable()
                            .filter(|n| self.plan.lookup(scope, n).owned())
                        {
                            self.builtin(
                                scope,
                                Builtin::View,
                                std::slice::from_ref(arg),
                                Some(name),
                                arg.span,
                            )?
                        } else {
                            self.expr(scope, arg)?
                        };
                        if self.ty(value).owned() {
                            temps.push(value);
                        }
                        values.push(value);
                    }
                    self.instruction(Instruction::Show(values, stmt.span));
                    for r in temps.into_iter().rev() {
                        self.discard(r);
                    }
                }
                StmtKind::Return { value } => {
                    let result = value.as_ref().map(|v| self.expr(scope, v)).transpose()?;
                    self.finish(End::Return(result));
                }
                StmtKind::Match { value, arms } => {
                    // Evaluate once. Exhaustiveness lets the last arm run
                    // unconditionally, with no synthetic fallthrough edge.
                    let subject = self.expr(scope, value)?;
                    let mut exits = Vec::new();
                    for (i, arm) in arms.iter().enumerate() {
                        let next = if i + 1 < arms.len() {
                            let p = arm.pattern.as_ref().ok_or("early wildcard")?;
                            let test = if let ExprKind::Case(_, tag, _) = p.kind {
                                self.emit(Op::IsCase(subject, tag), Ty::Bool)
                            } else {
                                let pattern = self.expr(scope, p)?;
                                self.emit(Op::Binary(&BinOp::Eq, subject, pattern), Ty::Bool)
                            };
                            let body = self.new_block();
                            let next = self.new_block();
                            self.finish(End::Branch(test, Edge::to(body), Edge::to(next)));
                            self.at = body;
                            Some(next)
                        } else {
                            None
                        };
                        let inner = self.plan.children[&(scope, arm.span.start, false)];
                        let binding = arm.binding();
                        if let Some((_, tag)) = binding {
                            let ty = self.plan.scopes[inner].slots[0];
                            let r = self.emit(Op::Unpack(subject, tag), ty);
                            self.bind(
                                Place {
                                    scope: inner,
                                    slot: 0,
                                },
                                r,
                            );
                        } else {
                            self.discard(subject);
                        }
                        // A multi-arm subject spans blocks and has its own slot.
                        // Every selected arm must release that snapshot, even
                        // when a later arm also has an Unpack instruction.
                        if arms.len() > 1 && matches!(self.ty(subject), Ty::Sum(_, false)) {
                            self.instruction(Instruction::Discard(subject));
                        }
                        self.statements(inner, &arm.body, usize::from(binding.is_some()))?;
                        if self.open() {
                            exits.push(self.at);
                        }
                        if let Some(next) = next {
                            self.at = next;
                        }
                    }
                    if !exits.is_empty() {
                        let join = self.new_block();
                        for block in exits {
                            self.at = block;
                            self.finish(End::Jump(Edge::to(join)));
                        }
                        self.at = join;
                    }
                }
                StmtKind::If {
                    condition,
                    then_body,
                    else_body,
                } => {
                    let test = self.expr(scope, condition)?;
                    let yes = self.new_block();
                    let no = self.new_block();
                    self.finish(End::Branch(test, Edge::to(yes), Edge::to(no)));
                    self.at = yes;
                    self.statements(self.child(scope, stmt, false)?, then_body, 0)?;
                    let yes_end = self.at;
                    self.at = no;
                    if let Some(other) = else_body {
                        self.statements(self.child(scope, stmt, true)?, other, 0)?;
                    }
                    let no_end = self.at;
                    if self.open() || self.function.blocks[yes_end].end.is_none() {
                        let join = self.new_block();
                        for end in [yes_end, no_end] {
                            self.at = end;
                            if self.open() {
                                self.finish(End::Jump(Edge::to(join)));
                            }
                        }
                        self.at = join;
                    }
                }
                StmtKind::While { condition, body } => {
                    self.loop_body(scope, stmt, Some(condition), None, body)?;
                }
                StmtKind::For {
                    init,
                    condition,
                    update,
                    body,
                } => {
                    let inner = self.child(scope, stmt, false)?;
                    if let Some(init) = init {
                        self.body(inner, std::slice::from_ref(init.as_ref()), 0)?;
                    }
                    self.loop_body(inner, stmt, condition.as_ref(), update.as_deref(), body)?;
                    self.release(inner);
                }
            }
        }
        Ok(())
    }

    fn child(&self, scope: usize, stmt: &Stmt, alternate: bool) -> Result<usize, String> {
        self.plan
            .children
            .get(&(scope, stmt.span.start, alternate))
            .copied()
            .ok_or_else(|| "missing lexical scope".into())
    }

    fn loop_body(
        &mut self,
        scope: usize,
        stmt: &Stmt,
        condition: Option<&'a Expr>,
        update: Option<&'a Expr>,
        body: &'a [Stmt],
    ) -> Result<(), String> {
        let head = self.new_block();
        self.finish(End::Jump(Edge::to(head)));
        self.at = head;
        let exit =
            if let Some(cond) = condition.filter(|c| !matches!(c.kind, ExprKind::Boolean(true))) {
                let test = self.expr(scope, cond)?;
                let enter = self.new_block();
                let exit = self.new_block();
                self.finish(End::Branch(test, Edge::to(enter), Edge::to(exit)));
                self.at = enter;
                Some(exit)
            } else {
                None
            };
        self.statements(self.child(scope, stmt, false)?, body, 0)?;
        if self.open() {
            if let Some(update) = update {
                let r = self.expr(scope, update)?;
                self.discard(r);
            }
            self.finish(End::Jump(Edge::to(head)));
        }
        if let Some(exit) = exit {
            self.at = exit;
        }
        Ok(())
    }

    fn direct_call(
        &mut self,
        scope: usize,
        callee: &Reference,
        args: &'a [Expr],
        span: Span,
        spawn: Option<Span>,
    ) -> Result<Reg, String> {
        let callee = self.load(scope, callee, span);
        let Ty::Function(def) = self.ty(callee) else {
            return Err("invalid call target".into());
        };
        let args = self.args(scope, args)?;
        let target = self.call_target(def, span)?;
        let mut ty = self.plan.results[target].ok_or("unresolved call result")?;
        if spawn.is_some() {
            ty = ty.spawned().ok_or("invalid task result")?;
        }
        Ok(self.emit(
            Op::Call {
                spawn,
                target,
                callee,
                args,
            },
            ty,
        ))
    }

    fn builtin(
        &mut self,
        scope: usize,
        op: Builtin,
        args: &'a [Expr],
        place: Option<&Reference>,
        span: Span,
    ) -> Result<Reg, String> {
        if op == Builtin::Spawn {
            let ExprKind::Call {
                callee,
                args: params,
                ..
            } = &args[0].kind
            else {
                return Err("missing task call".into());
            };
            return self.direct_call(scope, callee, params, args[0].span, Some(span));
        }
        let mut regs = Vec::with_capacity(args.len());
        let mut projection = None;
        if let Some(name) = place {
            if op == Builtin::Move {
                return Ok(self.load(scope, name, span));
            }
            let place = self.plan.place(scope, name);
            let ty = self.plan.lookup(scope, name);
            if let Some(member) = &name.member {
                projection = Some(self.plan.field(ty, member).ok_or("unknown field")?);
            }
            regs.push(self.emit(Op::Access(place), ty));
        }
        for arg in &args[regs.len()..] {
            regs.push(self.expr(scope, arg)?);
        }
        let mut types = regs.iter().map(|&r| self.ty(r)).collect::<Vec<_>>();
        if let Some((_, ty)) = projection {
            types[0] = ty;
        }
        let empty = if op == Builtin::Array && args.is_empty() {
            self.plan
                .empty_arrays
                .get(&(self.instance, span.start))
                .copied()
        } else {
            None
        };
        let ty = builtin_type(op, &types, empty).ok_or("invalid collection arguments")?;
        Ok(self.emit(Op::Builtin(op, regs, projection.map(|(i, _)| i), span), ty))
    }

    fn args(&mut self, scope: usize, args: &'a [Expr]) -> Result<Vec<Reg>, String> {
        args.iter().map(|arg| self.expr(scope, arg)).collect()
    }

    fn expr(&mut self, scope: usize, expr: &'a Expr) -> Result<Reg, String> {
        if let Some(&n) = self
            .plan
            .numbers
            .literals
            .get(&(self.instance, expr.span.start))
        {
            return Ok(self.emit(Op::Fixed(n), Ty::Fixed(n.kind())));
        }
        Ok(match &expr.kind {
            ExprKind::Try(value) | ExprKind::Propagate(value) => {
                // The failure edge exits this frame. Even when the success
                // type changes, only the active error payload is transferred.
                let source = self.expr(scope, value)?;
                let Ty::Sum(id, _) = self.ty(source) else {
                    return Err("expected Option or Result".into());
                };
                let cases = &self.plan.sums[id as usize].cases;
                let test = self.emit(Op::IsCase(source, 0), Ty::Bool);
                let failure = self.new_block();
                let success = self.new_block();
                self.finish(End::Branch(test, Edge::to(success), Edge::to(failure)));
                self.at = failure;
                let error = if self.ty(source) == self.function.result {
                    source
                } else {
                    let payload = if cases[1] == Ty::Nil {
                        None
                    } else {
                        Some(self.emit(Op::Unpack(source, 1), cases[1]))
                    };
                    self.emit(Op::Pack(1, payload), self.function.result)
                };
                self.finish(End::Return(Some(error)));
                self.at = success;
                if cases[0] == Ty::Nil {
                    self.discard(source);
                    self.emit(Op::Constant(&ExprKind::Nil), Ty::Nil)
                } else {
                    self.emit(Op::Unpack(source, 0), cases[0])
                }
            }
            ExprKind::Case(_, tag, payload) => {
                let value = payload.as_ref().map(|v| self.expr(scope, v)).transpose()?;
                let ty = self.plan.packed[&(self.instance, expr.span.start)];
                self.emit(Op::Pack(*tag, value), ty)
            }
            ExprKind::Variant(id, _) => self.emit(Op::Constant(&expr.kind), Ty::Enum(*id)),
            ExprKind::Wide(_) => return Err("missing literal width".into()),
            ExprKind::Cast { target, operand } => {
                let r = self.expr(scope, operand)?;
                let ty = Ty::numeric(*target);
                if self.ty(r) == ty {
                    r
                } else {
                    self.emit(Op::Cast(*target, r), ty)
                }
            }
            ExprKind::Integer(_) => self.emit(Op::Constant(&expr.kind), Ty::Int),
            ExprKind::Float(_) => self.emit(Op::Constant(&expr.kind), Ty::Float),
            ExprKind::Char(_) => self.emit(Op::Constant(&expr.kind), Ty::Char),
            ExprKind::StringLit(_) => self.emit(Op::Constant(&expr.kind), Ty::Str),
            ExprKind::Boolean(_) => self.emit(Op::Constant(&expr.kind), Ty::Bool),
            ExprKind::Nil => self.emit(Op::Constant(&expr.kind), Ty::Nil),
            ExprKind::Construct(id, args) => {
                let args = self.args(scope, args)?;
                self.emit(
                    Op::Construct(*id, args),
                    Ty::from(self.plan.records[*id as usize].construction(*id)),
                )
            }
            ExprKind::Identifier(name) => {
                let place = self.plan.place(scope, name);
                if place.scope == 0 {
                    if let Some(&literal) = self.plan.constants.get(&place.slot) {
                        // Reuse the checked width of the declaration in every
                        // specialization, without a capture or global slot.
                        let instance = std::mem::replace(&mut self.instance, 0);
                        let value = self.expr(0, literal);
                        self.instance = instance;
                        return value;
                    }
                }
                self.load(scope, name, expr.span)
            }
            ExprKind::Assignment { name, value } => {
                let r = self.expr(scope, value)?;
                if let Some(member) = &name.member {
                    let p = self.plan.place(scope, name);
                    let (field, _) = self
                        .plan
                        .field(self.plan.lookup(scope, name), member)
                        .ok_or("missing field")?;
                    return Ok(self.emit(Op::Update(p, field, r, expr.span), Ty::Nil));
                }
                self.instruction(Instruction::Store(self.plan.place(scope, name), r));
                if self.ty(r).owned() {
                    self.emit(Op::Constant(&ExprKind::Nil), Ty::Nil)
                } else {
                    r
                }
            }
            ExprKind::Grouped(e) => self.expr(scope, e)?,
            ExprKind::UnaryOp { op, operand } => {
                let r = self.expr(scope, operand)?;
                self.emit(Op::Unary(op, r), self.ty(r))
            }
            ExprKind::BinaryOp { left, op, right } => {
                let lhs = self.expr(scope, left)?;
                if matches!(op, BinOp::LogicalAnd | BinOp::LogicalOr) {
                    let rhs_block = self.new_block();
                    let join = self.new_block();
                    let skip = Edge {
                        target: join,
                        argument: Some(lhs),
                    };
                    let evaluate = Edge::to(rhs_block);
                    let (yes, no) = if *op == BinOp::LogicalAnd {
                        (evaluate, skip)
                    } else {
                        (skip, evaluate)
                    };
                    self.finish(End::Branch(lhs, yes, no));
                    self.at = rhs_block;
                    let rhs = self.expr(scope, right)?;
                    self.finish(End::Jump(Edge {
                        target: join,
                        argument: Some(rhs),
                    }));
                    self.at = join;
                    let result = self.register(Ty::Bool);
                    self.function.blocks[join].parameter = Some(result);
                    result
                } else {
                    let rhs = self.expr(scope, right)?;
                    let ty = self
                        .plan
                        .binary(op, self.ty(lhs), self.ty(rhs))
                        .ok_or("invalid binary operands")?;
                    self.emit(Op::Binary(op, lhs, rhs), ty)
                }
            }
            ExprKind::Builtin { op, args } => {
                let place = if op.needs_place() {
                    args.first().and_then(|arg| op.source(arg))
                } else {
                    None
                };
                self.builtin(scope, *op, args, place, expr.span)?
            }
            ExprKind::Call { callee, args, .. } => {
                if let Some(member) = &callee.member {
                    let receiver = self.plan.lookup(scope, callee);
                    let (Ty::Record(id, _) | Ty::Object(id)) = receiver else {
                        return Err("missing receiver".into());
                    };
                    // A class call snapshots the handle before evaluating the
                    // arguments. Only value structs need receiver writeback.
                    let place = self.plan.place(scope, callee);
                    let op = if matches!(receiver, Ty::Object(_)) {
                        Op::Load(place)
                    } else {
                        Op::Access(place)
                    };
                    let mut regs = vec![self.emit(op, receiver)];
                    regs.extend(self.args(scope, args)?);
                    if let Some(spec) = crate::ast::RecordDef::method(self.plan.records, id, member)
                        .filter(|s| s.dynamic)
                    {
                        return Ok(self.emit(
                            Op::Virtual(id, member, regs),
                            Ty::from(spec.result.unwrap()),
                        ));
                    }
                    let def = self.plan.method(id, member).ok_or("missing method")?;
                    let callee_reg = self.emit(Op::Closure(def), Ty::Function(def));
                    let target = self.call_target(def, expr.span)?;
                    let ty = self.plan.results[target].ok_or("unresolved method result")?;
                    return Ok(self.emit(
                        Op::Call {
                            spawn: None,
                            target,
                            callee: callee_reg,
                            args: regs,
                        },
                        ty,
                    ));
                }
                self.direct_call(scope, callee, args, expr.span, None)?
            }
        })
    }
}
