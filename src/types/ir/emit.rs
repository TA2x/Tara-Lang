//! Translate verified IR into owned, densely numbered bytecode.
use super::*;
mod captures;
use captures::Captures;
use tara::format::{self as bc, Code, Id, Kind, Value, NONE};

#[derive(Hash, Eq, PartialEq)]
enum Key<'a> {
    Fixed(Number),
    Int(i64),
    Float(u64),
    Bool(bool),
    Char(char),
    Str(&'a str),
    Nil,
}

#[derive(Default)]
struct Pool<'a> {
    ids: HashMap<Key<'a>, Id>,
    values: Vec<Value>,
    dispatch: Vec<bc::DispatchTable>,
    calls: HashMap<(u16, &'a str), (Code, Id)>,
}

fn id(n: usize) -> Result<Id, String> {
    if n >= NONE as usize {
        return Err("TBC index limit exceeded".into());
    }
    Ok(n as Id)
}

impl<'a> Pool<'a> {
    fn dispatch(
        &mut self,
        plan: &Checked,
        ids: &HashMap<usize, Id>,
        base: u16,
        name: &'a str,
    ) -> Result<(Code, Id), String> {
        if let Some(&entry) = self.calls.get(&(base, name)) {
            return Ok(entry);
        }
        let spec =
            crate::ast::RecordDef::method(plan.records, base, name).ok_or("unknown method")?;
        let mut signature = vec![Ty::Object(base)];
        signature.extend(spec.params.iter().map(|p| Ty::from(p.unwrap())));
        let mut key = (0, signature);
        let mut targets = vec![];
        let mut direct = None;
        for (i, record) in plan.records.iter().enumerate() {
            let concrete = i as u16;
            if record.abstract_type || !plan.accepts(Ty::Object(base), Ty::Object(concrete)) {
                continue;
            }
            let def = plan
                .method(concrete, name)
                .ok_or("missing virtual implementation")?;
            let receiver = Ty::from(plan.definitions[def].params[0].annotation.unwrap());
            key.0 = def;
            key.1[0] = receiver;
            let instance = plan
                .instances
                .get(&key)
                .ok_or("uncompiled virtual method")?;
            let target = *ids.get(instance).ok_or("missing virtual target")?;
            if plan.accepts(receiver, Ty::Object(base)) {
                direct = Some(target);
            }
            targets.push((concrete, target));
        }
        // A closed module with one reachable implementation can call it
        // directly if the static receiver satisfies its parameter type.
        let entry = if let Some(target) = direct.filter(|&t| targets.iter().all(|&(_, f)| f == t)) {
            (Code::Call, target)
        } else {
            let mut signature = key.1;
            signature[0] = Ty::Object(base);
            let params = signature.into_iter().map(kind).collect::<Result<_, _>>()?;
            let result = kind(Ty::from(spec.result.unwrap()))?;
            let index = id(self.dispatch.len())?;
            self.dispatch.push(bc::DispatchTable {
                params,
                result,
                targets,
            });
            (Code::Dispatch, index)
        };
        self.calls.insert((base, name), entry);
        Ok(entry)
    }

    fn constant(&mut self, expr: &'a ExprKind) -> Result<Id, String> {
        let key = match expr {
            ExprKind::Integer(i) => Key::Int(*i),
            ExprKind::Float(f) => Key::Float(f.to_bits()),
            ExprKind::Boolean(b) => Key::Bool(*b),
            ExprKind::Char(ch) => Key::Char(*ch),
            ExprKind::Variant(_, s) => Key::Str(s),
            ExprKind::StringLit(s) => Key::Str(s),
            ExprKind::Nil => Key::Nil,
            _ => return Err("expected literal".into()),
        };
        self.intern(key)
    }

    fn intern(&mut self, key: Key<'a>) -> Result<Id, String> {
        if let Some(&n) = self.ids.get(&key) {
            return Ok(n);
        }
        let n = id(self.values.len())?;
        self.values.push(match key {
            Key::Fixed(n) => Value::Fixed(n),
            Key::Int(i) => Value::Int(i),
            Key::Float(bits) => Value::Float(f64::from_bits(bits)),
            Key::Char(ch) => Value::Char(ch),
            Key::Bool(b) => Value::Bool(b),
            Key::Str(s) => Value::Str(s.into()),
            Key::Nil => Value::Nil,
        });
        self.ids.insert(key, n);
        Ok(n)
    }
}

fn kind(ty: Ty) -> Result<Kind, String> {
    Ok(match ty {
        Ty::Task(k) => k.task().ok_or("invalid task result")?,
        Ty::Sum(id, true) => Kind::OwnedSum(id),
        Ty::Sum(id, false) => Kind::Sum(id),
        Ty::Enum(_) => Kind::Str,
        Ty::Object(id) => Kind::Object(id),
        Ty::Weak(id) => Kind::Weak(id),
        Ty::Record(id, false) => Kind::Record(id),
        Ty::Record(id, true) => Kind::Resource(id),
        Ty::Fixed(k) => k,
        Ty::Int => Kind::Int,
        Ty::Float => Kind::Float,
        Ty::Bool => Kind::Bool,
        Ty::Char => Kind::Char,
        Ty::Str => Kind::Str,
        Ty::Json => Kind::Json,
        Ty::Nil => Kind::Nil,
        Ty::Array(k) => k.array().ok_or("invalid element type")?,
        Ty::Text => Kind::Text,
        Ty::Slice(k) => k
            .array()
            .and_then(|a| a.borrow(false))
            .ok_or("invalid slice type")?,
        Ty::MutSlice(k) => k
            .array()
            .and_then(|a| a.borrow(true))
            .ok_or("invalid mutable slice type")?,
        Ty::TextSlice => Kind::TextSlice,
        Ty::Function(_) => return Err("expected a data type, found a function".into()),
        Ty::Unknown => return Err("unresolved type".into()),
    })
}

struct Layout<'a> {
    env: &'a Captures,
    prologue: Vec<bc::Op>,
    hidden: Option<Id>,
    slots: Vec<Kind>,
    regs: Vec<Id>,
    locals: HashMap<Place, Id>,
    conversion: Option<Id>,
    unused_updates: Vec<bool>,
    drops: HashMap<usize, Vec<Id>>,
}

impl<'a> Layout<'a> {
    fn allocate(&mut self, k: Kind) -> Result<Id, String> {
        let r = id(self.slots.len())?;
        self.slots.push(k);
        Ok(r)
    }

    // Pin values live across edges and every view definition. Inside a
    // block, recycle scalar and owner temporaries after their last use.
    // Views borrow only lexical owners, never these temporary slots.
    fn new(plan: &Checked, f: &Function<'_>, env: &'a Captures) -> Result<Self, String> {
        let mut layout = Self {
            env,
            prologue: vec![],
            hidden: None,
            slots: vec![],
            regs: vec![NONE; f.registers.len()],
            locals: HashMap::new(),
            conversion: None,
            unused_updates: vec![false; f.registers.len()],
            drops: HashMap::new(),
        };
        for (slot, &ty) in f.parameters.iter().enumerate() {
            let r = layout.allocate(env.kind(ty)?)?;
            layout.locals.insert(
                Place {
                    scope: f.root,
                    slot,
                },
                r,
            );
        }
        if let Some(d) = f.definition.filter(|d| env.handles.contains_key(d)) {
            let slot = layout.allocate(env.handles[&d])?;
            layout.hidden = Some(slot);
            if let Some(&p) = env.declarations.get(&d) {
                layout.locals.insert(p, slot);
            }
            let places = &env.free[&d];
            for (i, &p) in places.iter().enumerate() {
                let local = if places.len() == 1 {
                    slot
                } else {
                    let k = env
                        .cells
                        .get(&p)
                        .copied()
                        .unwrap_or(env.kind(plan.scopes[p.scope].slots[p.slot])?);
                    let a = layout.allocate(k)?;
                    layout.prologue.push(bc::Op {
                        code: Code::Field,
                        a,
                        b: slot,
                        c: id(i)?,
                    });
                    a
                };
                layout.locals.insert(p, local);
            }
        }
        // Pin init slots immediately after the parameters. Error reporting
        // can recover the field by slot even when verification fails at a join.
        let mut init_slots = 0;
        if let Some(def) = f.definition {
            for stmt in plan.definitions[def].body {
                let StmtKind::FieldSlot { ty, .. } = stmt.kind else {
                    break;
                };
                let slot = f.parameters.len() + init_slots;
                let r = layout.allocate(kind(ty.into())?)?;
                layout.locals.insert(
                    Place {
                        scope: f.root,
                        slot,
                    },
                    r,
                );
                init_slots += 1;
            }
        }
        let mut discarded = vec![false; f.registers.len()];
        let mut identity = vec![false; f.registers.len()];
        let mut ranges = vec![(usize::MAX, 0, 0); f.registers.len()];
        let mut pos = 0usize;
        let mut starts = Vec::with_capacity(f.blocks.len());
        for (block, b) in f.blocks.iter().enumerate() {
            starts.push(pos + 1);
            let mut touch = |r: Reg, at: usize| {
                let range = &mut ranges[r];
                if range.0 == usize::MAX {
                    *range = (block, at, at);
                }
                if range.0 != block {
                    range.0 = usize::MAX - 1;
                }
                range.2 = at;
            };
            if let Some(r) = b.parameter {
                touch(r, pos);
            }
            for inst in &b.instructions {
                pos += 1;
                match inst {
                    Instruction::Release(_) => {}
                    Instruction::Store(_, r) if env.erased(f.registers[*r]) => {}
                    Instruction::Store(_, r) => touch(*r, pos),
                    Instruction::Discard(r) => {
                        discarded[*r] = true;
                        touch(*r, pos);
                    }
                    Instruction::Show(args, _) => {
                        for &r in args {
                            touch(r, pos);
                        }
                    }
                    Instruction::Let(r, op) => {
                        touch(*r, pos);
                        identity[*r] = matches!(op, Op::Load(_) | Op::Closure(_))
                            && env.erased(f.registers[*r]);
                        if let Op::Call { callee, .. } = op {
                            if !env.erased(f.registers[*callee]) {
                                touch(*callee, pos);
                            }
                        }
                        match op {
                            Op::Pack(_, Some(a))
                            | Op::IsCase(a, _)
                            | Op::Unpack(a, _)
                            | Op::Update(_, _, a, _)
                            | Op::Cast(_, a)
                            | Op::Unary(_, a) => touch(*a, pos),
                            Op::Binary(_, a, b) => {
                                touch(*a, pos);
                                touch(*b, pos);
                            }
                            Op::Construct(_, args)
                            | Op::Virtual(_, _, args)
                            | Op::Builtin(_, args, ..)
                            | Op::Call { args, .. } => {
                                for &a in args {
                                    touch(a, pos);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            pos += 1;
            match b.end.as_ref().unwrap() {
                End::Return(Some(r)) => touch(*r, pos),
                End::Jump(e) => {
                    if let Some(r) = e.argument {
                        touch(r, pos);
                    }
                }
                End::Branch(r, y, n) => {
                    touch(*r, pos);
                    for v in [y.argument, n.argument].into_iter().flatten() {
                        touch(v, pos);
                    }
                }
                End::Return(None) => {}
            }
            pos += 1;
        }
        // Avoid a load if its source cannot be overwritten before the last
        // read. Methods can update a record via a receiver slot, so
        // preserve record snapshots across intervening instructions.
        // A sole, adjacent store can instead be the producer's destination.
        // Keep independent copies across edges and intervening assignments.
        for (block, b) in f.blocks.iter().enumerate() {
            let mut next_write = HashMap::new();
            for (index, inst) in b.instructions.iter().enumerate().rev() {
                let pos = starts[block] + index;
                match inst {
                    // Access is a place alias, never a copy. A view is born
                    // directly in its unique, immutable local slot.
                    Instruction::Let(r, Op::Update(..)) if ranges[*r].1 == ranges[*r].2 => {
                        layout.unused_updates[*r] = true;
                    }
                    Instruction::Let(r, Op::Access(p)) => {
                        layout.regs[*r] = layout.local(plan, f.root, *p)?;
                    }
                    Instruction::Store(p, r) if f.registers[*r].view() => {
                        layout.regs[*r] = layout.local(plan, f.root, *p)?;
                    }
                    Instruction::Store(p, _) => {
                        next_write.insert(*p, pos);
                    }
                    Instruction::Let(r, op)
                        if !f.registers[*r].view()
                            && ranges[*r].0 == block
                            && !matches!(f.registers[*r], Ty::Function(_)) =>
                    {
                        let last = ranges[*r].2;
                        let alias = match op {
                            // Even an unused read of an uninitialized field must fail.
                            Op::Load(p)
                                if p.scope == f.root
                                    && (f.parameters.len()..f.parameters.len() + init_slots)
                                        .contains(&p.slot)
                                    && last == pos =>
                            {
                                None
                            }
                            Op::Load(p)
                                if (!matches!(f.registers[*r], Ty::Record(..))
                                    || last <= pos + 1)
                                    && next_write.get(p).is_none_or(|&write| last <= write) =>
                            {
                                Some(*p)
                            }
                            _ if last == pos + 1 => match b.instructions.get(index + 1) {
                                Some(Instruction::Store(p, src))
                                    if src == r
                                        && plan.scopes[p.scope].slots[p.slot]
                                            == f.registers[*r] =>
                                {
                                    Some(*p)
                                }
                                _ => None,
                            },
                            _ => None,
                        };
                        if let Some(p) = alias.filter(|p| !env.cells.contains_key(p)) {
                            layout.regs[*r] = layout.local(plan, f.root, p)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut order: Vec<_> = (0..ranges.len()).collect();
        order.sort_unstable_by_key(|&r| (ranges[r].1, r));
        let mut live = std::collections::BinaryHeap::<std::cmp::Reverse<(usize, Id)>>::new();
        let mut free: HashMap<Kind, Vec<Id>> = HashMap::new();
        for r in order {
            if layout.unused_updates[r]
                || layout.regs[r] != NONE
                || (identity[r] && ranges[r].1 == ranges[r].2)
            {
                continue;
            }
            let (block, start, end) = ranges[r];
            let k = env.kind(f.registers[r])?;
            while let Some(&std::cmp::Reverse((last, slot))) = live.peek() {
                if last >= start {
                    break;
                }
                live.pop();
                free.entry(layout.slots[slot as usize])
                    .or_default()
                    .push(slot);
            }
            let slot = if k.view() || block >= f.blocks.len() {
                layout.allocate(k)?
            } else {
                let slot = match free.get_mut(&k).and_then(Vec::pop) {
                    Some(slot) => slot,
                    None => layout.allocate(k)?,
                };
                live.push(std::cmp::Reverse((end, slot)));
                slot
            };
            layout.regs[r] = slot;
            // Only the temporaries allocated here own a separate handle.
            // Local aliases are released at scope exit, never at last read.
            if !discarded[r] && matches!(k, Kind::Object(_) | Kind::Weak(_) | Kind::Sum(_)) {
                layout.drops.entry(end).or_default().push(slot);
            }
        }
        Ok(layout)
    }

    fn local(&mut self, plan: &Checked<'_>, root: usize, p: Place) -> Result<Id, String> {
        if let Some(&r) = self.locals.get(&p) {
            return Ok(r);
        }
        let mut scope = p.scope;
        while scope != root {
            scope = plan.scopes[scope]
                .parent
                .ok_or("missing lexical environment")?;
        }
        let k = self
            .env
            .cells
            .get(&p)
            .copied()
            .unwrap_or(self.env.kind(plan.scopes[p.scope].slots[p.slot])?);
        let r = self.allocate(k)?;
        self.locals.insert(p, r);
        Ok(r)
    }
    fn optional(&self, r: Option<Reg>) -> Id {
        r.map_or(NONE, |r| self.regs[r])
    }
    fn edge(&self, e: &Edge) -> Result<bc::Edge, String> {
        Ok(bc::Edge {
            target: id(e.target)?,
            value: self.optional(e.argument),
        })
    }

    fn binary(
        &mut self,
        ops: &mut Vec<bc::Op>,
        op: &BinOp,
        dst: Reg,
        x: Reg,
        y: Reg,
        f: &Function<'_>,
    ) -> Result<(), String> {
        use BinOp::*;
        let (mut b, mut c) = (self.regs[x], self.regs[y]);
        let (left, right) = (kind(f.registers[x])?, kind(f.registers[y])?);
        let float = left == Kind::Float || right == Kind::Float;
        if float && left != right && !matches!(op, Eq | NotEq) {
            let tmp = match self.conversion {
                Some(slot) => slot,
                None => {
                    let slot = self.allocate(Kind::Float)?;
                    self.conversion = Some(slot);
                    slot
                }
            };
            let src = if left == Kind::Int { &mut b } else { &mut c };
            ops.push(bc::Op {
                code: Code::ToFloat,
                a: tmp,
                b: *src,
                c: 0,
            });
            *src = tmp;
        }
        let code = match op {
            Eq => Code::Eq,
            NotEq => Code::Ne,
            _ if left.extended() => op.fixed_code(),
            Add if left == Kind::Str => Code::Concat,
            Add if float => Code::AddF,
            Sub if float => Code::SubF,
            Mul if float => Code::MulF,
            Div if float => Code::DivF,
            Mod if float => Code::RemF,
            Lt if float => Code::LtF,
            LtEq if float => Code::LeF,
            Gt if float => Code::GtF,
            GtEq if float => Code::GeF,
            Add => Code::AddI,
            Sub => Code::SubI,
            Mul => Code::MulI,
            Div => Code::DivI,
            Mod => Code::RemI,
            Lt => Code::LtI,
            LtEq => Code::LeI,
            Gt => Code::GtI,
            GtEq => Code::GeI,
            LogicalAnd | LogicalOr => return Err("unlowered logical operator".into()),
        };
        ops.push(bc::Op {
            code,
            a: self.regs[dst],
            b,
            c,
        });
        Ok(())
    }
}

fn list(layout: &Layout, lists: &mut Vec<Vec<Id>>, args: &[Reg]) -> Result<Id, String> {
    let index = id(lists.len())?;
    let values: Vec<_> = args.iter().map(|&r| layout.regs[r]).collect();
    if values.contains(&NONE) {
        return Err("missing argument slot".into());
    }
    lists.push(values);
    Ok(index)
}

fn emit_drops(layout: &Layout, position: usize, ops: &mut Vec<bc::Op>) {
    if let Some(slots) = layout.drops.get(&position) {
        for &a in slots {
            ops.push(bc::Op {
                code: Code::Drop,
                a,
                b: 0,
                c: 0,
            });
        }
    }
}

// The range must have exactly one observable use. Stop at any
// instruction we cannot prove harmless. Keep Drop at the original
// definition so the verifier still enforces outstanding loans and
// source diagnostic offsets remain stable.
fn fuse_range_sums(ops: &mut [bc::Op], lists: &[Vec<Id>], end: bc::End) {
    for i in 0..ops.len().saturating_sub(1) {
        let range = ops[i];
        let sum = ops[i + 1];
        if range.code != Code::Range
            || sum.code != Code::ArraySum
            || sum.c != 0
            || lists[sum.b as usize] != [range.a]
        {
            continue;
        }
        let mut tail = ops[i + 2..].iter();
        let next = tail.find(|op| op.code != Code::Show || lists[op.a as usize].contains(&range.a));
        if next.is_some_and(|op| op.code == Code::Drop && op.a == range.a)
            || (next.is_none() && matches!(end,bc::End::Return(r) if r!=range.a))
        {
            ops[i] = bc::Op {
                code: Code::Drop,
                a: range.a,
                b: 0,
                c: 0,
            };
            ops[i + 1] = bc::Op {
                code: Code::SumRange,
                a: sum.a,
                b: range.b,
                c: 0,
            };
        }
    }
}

fn function<'a>(
    plan: &Checked<'a>,
    f: &Function<'a>,
    pool: &mut Pool<'a>,
    ids: &HashMap<usize, Id>,
    spans: &mut HashMap<(usize, usize), Span>,
    env: &Captures,
) -> Result<bc::Function, String> {
    let mut layout = Layout::new(plan, f, env)?;
    let mut lists = vec![];
    let mut blocks = vec![];
    let result = env.kind(f.result)?;
    for slot in 0..f.parameters.len() {
        let p = Place {
            scope: f.root,
            slot,
        };
        if let Some(&k) = env.cells.get(&p) {
            let a = layout.allocate(k)?;
            layout.locals.insert(p, a);
            layout.prologue.push(bc::Op {
                code: Code::Construct,
                a,
                b: id(lists.len())?,
                c: 0,
            });
            lists.push(vec![id(slot)?]);
        }
    }
    let mut position = 0;
    for block in &f.blocks {
        let mut ops = Vec::with_capacity(block.instructions.len());
        ops.append(&mut layout.prologue);
        for (index, inst) in block.instructions.iter().enumerate() {
            position += 1;
            if plan.collections {
                match inst {
                    Instruction::Let(
                        _,
                        Op::Field(_, _, span)
                        | Op::Update(_, _, _, span)
                        | Op::Call {
                            spawn: Some(span), ..
                        }
                        | Op::Take(_, span)
                        | Op::Builtin(_, _, _, span),
                    )
                    | Instruction::Show(_, span) => {
                        spans.insert((blocks.len(), ops.len()), *span);
                    }
                    _ => {}
                }
            }
            match inst {
                Instruction::Release(p) if env.erased(plan.scopes[p.scope].slots[p.slot]) => {
                    continue
                }
                Instruction::Release(p) => ops.push(bc::Op {
                    code: Code::Drop,
                    a: layout.local(plan, f.root, *p)?,
                    b: 0,
                    c: 0,
                }),
                Instruction::Discard(r) => ops.push(bc::Op {
                    code: Code::Drop,
                    a: layout.regs[*r],
                    b: 0,
                    c: 0,
                }),
                Instruction::Store(p, r) => {
                    // Function identity was resolved statically. Calls refer to
                    // the concrete specialization directly, without a handle.
                    if env.erased(f.registers[*r]) {
                        continue;
                    }
                    let a = layout.local(plan, f.root, *p)?;
                    if env.cells.contains_key(p) {
                        let src = layout.regs[*r];
                        if f.bindings.contains(&(blocks.len(), index)) {
                            ops.push(bc::Op {
                                code: Code::Construct,
                                a,
                                b: id(lists.len())?,
                                c: 0,
                            });
                            lists.push(vec![src]);
                        } else {
                            ops.push(bc::Op {
                                code: Code::Update,
                                a,
                                b: 0,
                                c: src,
                            });
                        }
                    } else if a == layout.regs[*r] {
                        continue;
                    } else {
                        ops.push(bc::Op {
                            code: if f.registers[*r].owned() {
                                Code::Take
                            } else {
                                Code::Move
                            },
                            a,
                            b: layout.regs[*r],
                            c: 0,
                        });
                    }
                }
                Instruction::Show(args, _) => {
                    let mut values = vec![];
                    for &r in args {
                        if matches!(f.registers[r], Ty::Function(_)) {
                            let slot = layout.allocate(Kind::Str)?;
                            ops.push(bc::Op {
                                code: Code::Const,
                                a: slot,
                                b: pool.intern(Key::Str("<func>"))?,
                                c: 0,
                            });
                            values.push(slot);
                        } else {
                            values.push(layout.regs[r]);
                        }
                    }
                    let a = id(lists.len())?;
                    lists.push(values);
                    ops.push(bc::Op {
                        code: Code::Show,
                        a,
                        b: 0,
                        c: 0,
                    });
                }
                Instruction::Let(r, op) => {
                    let a = layout.regs[*r];
                    let (code, b, c) = match op {
                        Op::Pack(tag, value) => (Code::Pack, layout.optional(*value), *tag),
                        Op::IsCase(src, tag) => (Code::IsCase, layout.regs[*src], *tag),
                        Op::Unpack(src, tag) => (Code::Unpack, layout.regs[*src], *tag),
                        Op::Construct(_, args) => {
                            (Code::Construct, list(&layout, &mut lists, args)?, 0)
                        }
                        Op::Field(p, i, _) => {
                            (Code::Field, layout.local(plan, f.root, *p)?, id(*i)?)
                        }
                        Op::Update(p, i, r, _) => {
                            ops.push(bc::Op {
                                code: Code::Update,
                                a: layout.local(plan, f.root, *p)?,
                                b: id(*i)?,
                                c: layout.regs[*r],
                            });
                            if a == NONE {
                                emit_drops(&layout, position, &mut ops);
                                continue;
                            }
                            (Code::Const, pool.intern(Key::Nil)?, 0)
                        }
                        Op::Fixed(n) => (Code::Const, pool.intern(Key::Fixed(*n))?, 0),
                        Op::Cast(_, src) => (Code::Cast, layout.regs[*src], 0),
                        Op::Native(package, name) if package.starts_with('@') => {
                            let service = tara::standard::Service::ALL
                                .iter()
                                .find(|s| {
                                    let spec = s.signature();
                                    spec.module == &package[1..] && spec.name == *name
                                })
                                .ok_or("unknown standard function")?;
                            (Code::Service, *service as Id, 0)
                        }
                        Op::Native(package, name) => (
                            Code::Native,
                            pool.intern(Key::Str(package))?,
                            pool.intern(Key::Str(name))?,
                        ),
                        Op::Constant(lit) => (Code::Const, pool.constant(lit)?, 0),
                        Op::Closure(_) | Op::Load(_) if env.erased(f.registers[*r]) => {
                            if a == NONE {
                                continue;
                            }
                            (Code::Const, pool.intern(Key::Nil)?, 0)
                        }
                        Op::Closure(d) => {
                            let places = &env.free[d];
                            let args = places
                                .iter()
                                .map(|p| layout.local(plan, f.root, *p))
                                .collect::<Result<Vec<_>, _>>()?;
                            if args.len() == 1 {
                                (Code::Move, args[0], 0)
                            } else {
                                let idx = id(lists.len())?;
                                lists.push(args);
                                (Code::Construct, idx, 0)
                            }
                        }
                        Op::Load(p) if env.cells.contains_key(p) => {
                            (Code::Field, layout.local(plan, f.root, *p)?, 0)
                        }
                        Op::Access(_) => continue,
                        Op::Take(p, _) => (Code::Take, layout.local(plan, f.root, *p)?, 0),
                        Op::Builtin(Builtin::Await, args, _, _) => {
                            (Code::Await, layout.regs[args[0]], 0)
                        }
                        Op::Builtin(Builtin::Sleep, args, _, _) => {
                            (Code::Sleep, layout.regs[args[0]], 0)
                        }
                        Op::Builtin(Builtin::Yield, ..) => (Code::Yield, 0, 0),
                        Op::Builtin(op, args, field, _) => {
                            let code = match op {
                                Builtin::Range => Code::Range,
                                Builtin::SumRange => Code::SumRange,
                                Builtin::Sum => Code::ArraySum,
                                Builtin::Contains => Code::Contains,
                                Builtin::Reverse => Code::Reverse,
                                Builtin::Sort => Code::Sort,
                                Builtin::Weak => Code::Downgrade,
                                Builtin::Alive => Code::Alive,
                                Builtin::Upgrade => Code::Upgrade,
                                Builtin::Array => Code::NewArray,
                                Builtin::Text => Code::NewText,
                                Builtin::View => Code::Borrow,
                                Builtin::ViewMut => Code::BorrowMut,
                                Builtin::Get => Code::Get,
                                Builtin::Set => Code::Set,
                                Builtin::Len => Code::Len,
                                Builtin::Push => Code::Push,
                                Builtin::Clone => Code::CopyBuffer,
                                Builtin::Spawn
                                | Builtin::Await
                                | Builtin::Sleep
                                | Builtin::Yield
                                | Builtin::Move => return Err("unlowered built-in".into()),
                            };
                            (
                                code,
                                list(&layout, &mut lists, args)?,
                                field.map(|i| id(i + 1)).transpose()?.unwrap_or(0),
                            )
                        }
                        Op::Load(_) if a == NONE => continue,
                        Op::Load(p) => (Code::Move, layout.local(plan, f.root, *p)?, 0),
                        Op::Unary(op, src) => {
                            let code = match op {
                                UnOp::Not => Code::Not,
                                UnOp::Neg if matches!(f.registers[*r], Ty::Fixed(_)) => Code::NegN,
                                UnOp::Neg if f.registers[*r] == Ty::Int => Code::NegI,
                                UnOp::Neg => Code::NegF,
                            };
                            (code, layout.regs[*src], 0)
                        }
                        Op::Binary(op, x, y) => {
                            layout.binary(&mut ops, op, *r, *x, *y, f)?;
                            emit_drops(&layout, position, &mut ops);
                            continue;
                        }
                        Op::Virtual(base, name, args) => {
                            let (code, target) = pool.dispatch(plan, ids, *base, name)?;
                            (code, target, list(&layout, &mut lists, args)?)
                        }
                        Op::Call {
                            spawn,
                            target,
                            callee,
                            args,
                        } => {
                            let Ty::Function(def) = f.registers[*callee] else {
                                unreachable!()
                            };
                            let code = if spawn.is_some() {
                                Code::Spawn
                            } else if plan.definitions[def].name.contains('.')
                                && matches!(f.registers[args[0]], Ty::Record(..))
                            {
                                Code::Invoke
                            } else {
                                Code::Call
                            };
                            let index = list(&layout, &mut lists, args)?;
                            if env.handles.contains_key(&def) {
                                lists[index as usize].push(layout.regs[*callee]);
                            }
                            (code, ids[target], index)
                        }
                    };
                    if code != Code::Move || a != b {
                        ops.push(bc::Op { code, a, b, c });
                    }
                }
            }
            emit_drops(&layout, position, &mut ops);
        }
        position += 2;
        let end = match block.end.as_ref().unwrap() {
            End::Jump(e) => bc::End::Jump(layout.edge(e)?),
            End::Branch(r, y, n) => {
                bc::End::Branch(layout.regs[*r], layout.edge(y)?, layout.edge(n)?)
            }
            End::Return(r) => bc::End::Return(layout.optional(*r)),
        };
        fuse_range_sums(&mut ops, &lists, end);
        blocks.push(bc::Block {
            param: layout.optional(block.parameter),
            ops,
            end,
        });
    }
    let name = f
        .definition
        .map_or("entry", |def| plan.definitions[def].name);
    Ok(bc::Function {
        name: name.into(),
        arity: id(f.parameters.len() + usize::from(layout.hidden.is_some()))?,
        result,
        slots: layout.slots,
        lists,
        blocks,
    })
}

pub fn bytecode(
    plan: &Checked<'_>,
    sources: &crate::project::Sources,
) -> Result<tara::Verified, String> {
    let module = compile(plan)?;
    let verified = translate(plan, &module, sources)?;
    if sources.0.len() > 1 || plan.has_native() {
        super::link::trim(verified)
    } else {
        Ok(verified)
    }
}

pub(super) fn translate<'a>(
    plan: &Checked<'a>,
    module: &Module<'a>,
    sources: &crate::project::Sources,
) -> Result<tara::Verified, String> {
    let mut pool = Pool::default();
    let env = Captures::analyze(plan, module)?;
    let ids = module
        .keys()
        .enumerate()
        .map(|(i, &key)| Ok((key, id(i)?)))
        .collect::<Result<HashMap<_, _>, String>>()?;
    let mut spans = vec![HashMap::new(); module.len()];
    let functions = module
        .values()
        .zip(&mut spans)
        .map(|(f, map)| function(plan, f, &mut pool, &ids, map, &env))
        .collect::<Result<_, _>>()?;
    tara::verify_with_context(
        bc::Module {
            sums: if plan.sums.iter().any(|s| !s.cases.is_empty()) {
                plan.sums
                    .iter()
                    .map(|sum| {
                        if sum.cases.is_empty() {
                            Ok(vec![Kind::Nil])
                        } else {
                            sum.cases.iter().copied().map(kind).collect()
                        }
                    })
                    .collect::<Result<_, String>>()?
            } else {
                vec![]
            },
            hierarchy: if !env.shapes.is_empty()
                || plan.sums.iter().any(|s| !s.cases.is_empty())
                || !pool.dispatch.is_empty()
                || plan
                    .records
                    .iter()
                    .any(|r| r.abstract_type || !r.supers.is_empty())
            {
                plan.records
                    .iter()
                    .map(|r| bc::Hierarchy {
                        supers: r.supers.clone(),
                        abstract_type: r.abstract_type,
                    })
                    .chain(env.shapes.iter().map(|_| bc::Hierarchy {
                        supers: vec![],
                        abstract_type: false,
                    }))
                    .collect()
            } else {
                vec![]
            },
            shapes: plan
                .records
                .iter()
                .map(|def| def.fields.iter().map(|(_, t)| kind((*t).into())).collect())
                .chain(env.shapes.into_iter().map(Ok))
                .collect::<Result<_, _>>()?,
            dispatch: pool.dispatch,
            constants: pool.values,
            functions,
        },
        |f, b, i, error| {
            if error.contains("uninitialized") {
                if let Some(def) = module.values().nth(f).and_then(|func| func.definition) {
                    let def = plan.definitions[def];
                    let field = error
                        .split_whitespace()
                        .last()
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|slot| slot.checked_sub(def.params.len()))
                        .and_then(|idx| def.body.get(idx));
                    if let Some(Stmt {
                        kind: StmtKind::FieldSlot { name, .. },
                        ..
                    }) = field
                    {
                        let span = spans[f].get(&(b, i)).copied().unwrap_or(def.span);
                        let msg = format!(
                            "field '{}' must be initialized before use on every path through init",
                            name.trim_start_matches('#')
                        );
                        return format!(
                            "\n{}",
                            Diagnostic::new("E4302", span, msg).report(sources)
                        );
                    }
                }
            }
            if let Some(&span) = spans[f].get(&(b, i)) {
                let diagnostic = Diagnostic::new("E4102", span, error);
                format!("\n{}", diagnostic.report(sources))
            } else {
                error
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer::Lexer, parser::Parser, resolver::resolve, types::check};

    fn build(source: &str) -> Result<tara::Verified, String> {
        let program = resolve(Parser::new(Lexer::new(source)).parse_program().unwrap()).unwrap();
        bytecode(
            &check(&program).unwrap(),
            &crate::project::Sources::load("test.tara", source.into()).unwrap(),
        )
    }

    #[test]
    fn recycles_slots_and_pools_constants() {
        let source = format!("make x=0 {} show(x)", "x=x+1 ".repeat(1000));
        let verified = build(&source).unwrap();
        let m = verified.module();
        assert_eq!(m.constants.len(), 2);
        assert_eq!(m.functions[0].slots.len(), 2);
        assert_eq!(m.functions[0].blocks[0].ops.len(), 2002);
        let bytes = bc::encode(m).unwrap();
        assert_eq!(bc::decode(&bytes).unwrap(), *m);
        assert_eq!(bytes, bc::encode(build(&source).unwrap().module()).unwrap());
    }

    #[test]
    fn owner_temporaries_are_bounded_and_stores_are_fused() {
        let repeated = "a=clone(a) clone(a) ".repeat(1000);
        let module = build(&format!("make a=array(1) {repeated} show(a)")).unwrap();
        let f = &module.module().functions[0];
        assert_eq!(f.slots.iter().filter(|&&k| k == Kind::Array).count(), 2);
        assert!(!f.blocks[0].ops.iter().any(|op| op.code == Code::Take));
    }

    #[test]
    fn never_silently_drops_captures() {
        let program = build("make x=1 func f(){return x} show(f())").unwrap();
        assert_eq!(program.module().functions[1].arity, 1);
    }
}
