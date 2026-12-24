//! The only way into the executor is through a verified, immutable module.
use crate::format::*;
use std::collections::VecDeque;

pub struct Verified(Module);
impl Verified {
    pub fn into_module(self) -> Module {
        self.0
    }
    pub fn module(&self) -> &Module {
        &self.0
    }
}

pub fn verify(module: Module) -> Result<Verified, String> {
    verify_with_context(module, |_, _, _, error| error)
}

/// Attach compiler diagnostics only on failure. Artifacts carry no source
/// paths or spans and the same verifier always decides acceptance.
pub fn verify_with_context(
    module: Module,
    explain: impl Fn(usize, usize, usize, String) -> String,
) -> Result<Verified, String> {
    if module.constants.iter().any(|v| {
        matches!(
            v,
            Value::Record(..)
                | Value::Object(..)
                | Value::Weak(..)
                | Value::Json(_)
                | Value::Task(..)
                | Value::Owned(_)
                | Value::Slice(_)
        ) || v.kind().sum().is_some()
            || matches!(v, Value::Fixed(n) if !n.kind().extended())
    }) {
        return Err("non-scalar constant".into());
    }
    let entry = module.functions.first().ok_or("missing entry")?;
    if entry.arity != 0 || entry.result != Kind::Nil {
        return Err("invalid entry signature".into());
    }
    // Closure environments may hold earlier object shapes. Include
    // subtypes in this check: an upcast must not introduce a back edge.
    let mut last: Vec<_> = (0..module.shapes.len()).collect();
    for (i, h) in module.hierarchy.iter().enumerate() {
        for &parent in &h.supers {
            let slot = last.get_mut(parent as usize).ok_or("invalid supertype")?;
            *slot = (*slot).max(i);
        }
    }
    let mut depth = vec![0usize; module.shapes.len()];
    let mut resources = Vec::with_capacity(module.shapes.len());
    for (i, fields) in module.shapes.iter().enumerate() {
        if fields.iter().any(|k| match k {
            Kind::Object(t) => {
                let t = *t as usize;
                if t >= i || last[t] >= i {
                    true
                } else {
                    depth[i] = depth[i].max(depth[t] + 1);
                    depth[i] > 64
                }
            }
            Kind::Task(_) => true,
            Kind::Weak(id) => *id as usize >= module.shapes.len(),
            _ => k.shape().is_some() || k.sum().is_some() || k.view() || *k == Kind::Nil,
        }) {
            return Err("invalid struct field".into());
        }
        if let Some(h) = module.hierarchy.get(i) {
            for &parent in &h.supers {
                depth[parent as usize] = depth[parent as usize].max(depth[i]);
            }
        }
        resources.push(fields.iter().any(|k| k.owned()));
    }
    let mut sum_owners = Vec::with_capacity(module.sums.len());
    for variants in &module.sums {
        if variants.is_empty()
            || variants.len() > 1024
            || variants.iter().any(|k| {
                k.view()
                    || matches!(k, Kind::Task(_))
                    || k.sum().is_some()
                    || k.shape().is_some_and(|id| {
                        id as usize >= resources.len()
                            || (matches!(k, Kind::Record(_) | Kind::Resource(_))
                                && k.owned() != resources[id as usize])
                    })
            })
        {
            return Err("invalid sum layout".into());
        }
        sum_owners.push(variants.iter().any(|k| k.owned()));
    }
    let invalid_sum = |k: &Kind| {
        k.sum()
            .is_some_and(|id| sum_owners.get(id as usize) != Some(&k.owned()))
    };
    for f in &module.functions {
        for k in f.slots.iter().chain([&f.result]) {
            if matches!(k, Kind::Task(_)) && k.task_result().is_none_or(|r| invalid_sum(&r)) {
                return Err("invalid task result type".into());
            }
            if invalid_sum(k) {
                return Err("invalid sum ownership or layout".into());
            }
            if let Some(id) = k.shape() {
                if id as usize >= resources.len()
                    || (!matches!(k, Kind::Object(_) | Kind::Weak(_))
                        && resources[id as usize] != k.owned())
                {
                    return Err("invalid struct layout or ownership".into());
                }
            }
        }
        if f.arity as usize > f.slots.len()
            || f.slots.len() > NONE as usize
            || f.blocks.is_empty()
            || f.blocks[0].param != NONE
        {
            return Err("invalid frame layout".into());
        }
        if f.result.view() || f.slots[..f.arity as usize].iter().any(|k| k.view()) {
            return Err("view cannot escape its frame".into());
        }
        if f.lists
            .iter()
            .flatten()
            .any(|&r| r as usize >= f.slots.len())
        {
            return Err("invalid argument list slot".into());
        }
    }
    let mut budget = 32_000_000;
    if !module.hierarchy.is_empty() && module.hierarchy.len() != module.shapes.len() {
        return Err("incomplete class metadata".into());
    }
    for (i, h) in module.hierarchy.iter().enumerate() {
        if h.supers.len() > 64 || h.supers.windows(2).any(|w| w[0] >= w[1]) {
            return Err("invalid supertype list".into());
        }
        for &parent in &h.supers {
            let p = parent as usize;
            if p >= i {
                return Err("invalid base class".into());
            }
            charge(
                &mut budget,
                module.shapes[p].len() + module.hierarchy[p].supers.len(),
            )?;
            if !module.shapes[i].starts_with(&module.shapes[p])
                || !module.hierarchy[p]
                    .supers
                    .iter()
                    .all(|s| h.supers.binary_search(s).is_ok())
            {
                return Err("incompatible base layout".into());
            }
        }
    }
    // Establish total coverage once. A dispatch then needs only the
    // concrete type ID, with no name lookup, parent walk or heap work.
    for table in &module.dispatch {
        let Some(&Kind::Object(base)) = table.params.first() else {
            return Err("missing dispatch receiver".into());
        };
        if base as usize >= module.hierarchy.len()
            || table.params.iter().chain([&table.result]).any(|k| {
                k.view()
                    || matches!(k, Kind::Task(_))
                    || invalid_sum(k)
                    || k.shape()
                        .is_some_and(|id| id as usize >= module.shapes.len())
            })
        {
            return Err("invalid dispatch signature".into());
        }
        charge(&mut budget, module.hierarchy.len())?;
        let mut targets = table.targets.iter();
        for (id, h) in module.hierarchy.iter().enumerate() {
            if h.abstract_type || !module.subtype(id as Id, base) {
                continue;
            }
            let &(actual, func) = targets.next().ok_or("incomplete dispatch table")?;
            let callee = module
                .functions
                .get(func as usize)
                .filter(|_| func != 0)
                .ok_or("invalid dispatch target")?;
            charge(&mut budget, table.params.len())?;
            if actual as usize != id
                || callee.arity as usize != table.params.len()
                || callee.result != table.result
                || callee.slots[1..callee.arity as usize] != table.params[1..]
            {
                return Err("incompatible dispatch target".into());
            }
            assign(&module, Kind::Object(actual), callee.slots[0])?;
        }
        if targets.next().is_some() {
            return Err("unexpected dispatch target".into());
        }
    }
    let mut methods = vec![false; module.functions.len()];
    for op in module
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.ops)
    {
        if op.code == Code::Invoke {
            *methods
                .get_mut(op.b as usize)
                .ok_or("invalid method target")? = true;
        }
    }
    for (index, f) in module.functions.iter().enumerate() {
        if (index == 0 || methods[index])
            && f.blocks[0]
                .ops
                .first()
                .is_some_and(|op| matches!(op.code, Code::Native | Code::Service))
        {
            return Err("native or standard wrapper cannot be an entry or method".into());
        }
        check_function(&module, f, methods[index], &mut budget, |b, i, e| {
            explain(index, b, i, e)
        })
        .map_err(|e| format!("function {index}: {e}"))?;
    }
    Ok(Verified(module))
}

fn charge(budget: &mut usize, n: usize) -> Result<(), String> {
    *budget = budget
        .checked_sub(n)
        .ok_or("verification work limit exceeded")?;
    Ok(())
}
fn mark(bits: &mut [u64], r: Id) {
    bits[r as usize / 64] |= 1u64 << (r % 64);
}
fn clear(bits: &mut [u64], r: Id) {
    bits[r as usize / 64] &= !(1u64 << (r % 64));
}
fn kind(f: &Function, r: Id) -> Result<Kind, String> {
    f.slots
        .get(r as usize)
        .copied()
        .ok_or_else(|| format!("invalid slot {r}"))
}
fn read(f: &Function, bits: &[u64], r: Id) -> Result<Kind, String> {
    let k = kind(f, r)?;
    if bits[r as usize / 64] & (1u64 << (r % 64)) == 0 {
        let reason = if matches!(k, Kind::Task(_)) {
            "task already awaited, moved or not initialized in slot"
        } else if k.owned() {
            "use after move or uninitialized owner"
        } else if k.view() {
            "invalidated or uninitialized view (conflicting access) in slot"
        } else {
            "uninitialized slot"
        };
        return Err(format!("{reason} {r}"));
    }
    Ok(k)
}
fn assign(m: &Module, actual: Kind, expected: Kind) -> Result<(), String> {
    if matches!((actual,expected),(Kind::Object(child),Kind::Object(parent)) if m.subtype(child,parent))
    {
        Ok(())
    } else {
        expect(actual, expected)
    }
}
fn expect(actual: Kind, expected: Kind) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("expected {expected:?}, got {actual:?}"))
    }
}

// A view has a fixed owner slot. Conflicting accesses kill its
// availability bit. A conflict matters only if a later path reads that
// view, so the last use ends the loan without explicit lifetime syntax.
#[derive(Default)]
struct Loans(std::collections::HashMap<Id, Borrowers>);
#[derive(Default)]
struct Borrowers {
    shared: Vec<Id>,
    exclusive: Vec<Id>,
}
impl Loans {
    fn collect(f: &Function) -> Result<Self, String> {
        let mut loans = Self::default();
        if !f.slots.iter().any(|k| k.view()) {
            return Ok(loans);
        }
        let mut defined = vec![false; f.slots.len()];
        for op in f.blocks.iter().flat_map(|b| &b.ops) {
            if !matches!(op.code, Code::Borrow | Code::BorrowMut) {
                continue;
            }
            let owner = *f
                .lists
                .get(op.b as usize)
                .and_then(|args| args.first())
                .ok_or("missing loan source")?;
            if !kind(f, op.a)?.view() || std::mem::replace(&mut defined[op.a as usize], true) {
                return Err("invalid or duplicate view definition".into());
            }
            let borrowers = loans.0.entry(owner).or_default();
            match op.code {
                Code::Borrow => borrowers.shared.push(op.a),
                _ => borrowers.exclusive.push(op.a),
            }
        }
        Ok(loans)
    }

    fn access(
        &self,
        bits: &mut [u64],
        owner: Id,
        write: bool,
        budget: &mut usize,
    ) -> Result<(), String> {
        if let Some(views) = self.0.get(&owner) {
            // A shared read never needs to scan the other readers.
            let shared = if write { views.shared.as_slice() } else { &[] };
            charge(budget, views.exclusive.len() + shared.len())?;
            for &view in views.exclusive.iter().chain(shared) {
                clear(bits, view);
            }
        }
        Ok(())
    }
}

fn instruction(
    m: &Module,
    loans: &Loans,
    f: &Function,
    op: Op,
    bits: &mut [u64],
    budget: &mut usize,
) -> Result<(), String> {
    use Code::*;
    use Kind::*;
    let Op { code, a, b, c } = op;
    let get = |r| read(f, bits, r);
    let list = |n: Id| f.lists.get(n as usize).ok_or("invalid argument list");
    let fields = |k: Kind| {
        k.shape()
            .filter(|_| !matches!(k, Weak(_)))
            .map(|id| &m.shapes[id as usize])
            .ok_or("expected struct")
    };
    let result = match code {
        Service => {
            crate::standard::validate(m, f, op)?;
            f.result
        }
        Native => {
            crate::native::validate(m, f, op)?;
            f.result
        }
        Pack | IsCase | Unpack => {
            let sum = if code == Pack { kind(f, a)? } else { get(b)? };
            let id = sum.sum().ok_or("expected tagged value")?;
            let &payload = m.sums[id as usize]
                .get(c as usize)
                .ok_or("invalid case index")?;
            if code == IsCase {
                Bool
            } else if code == Pack {
                if payload == Nil {
                    if b != NONE {
                        return Err("unexpected variant payload".into());
                    }
                } else {
                    assign(m, get(b)?, payload)?;
                    if payload.owned() {
                        loans.access(bits, b, true, budget)?;
                        clear(bits, b);
                    }
                }
                sum
            } else {
                if payload == Nil {
                    return Err("case has no payload".into());
                }
                if sum.owned() {
                    clear(bits, b);
                }
                payload
            }
        }
        Downgrade | Alive | Upgrade => {
            let &[r] = list(b)?.as_slice() else {
                return Err("expected one reference".into());
            };
            if c != 0 {
                return Err("reserved reference operand".into());
            }
            match (code, get(r)?) {
                (Downgrade, Object(id)) => Weak(id),
                (Alive, Weak(_)) => Bool,
                (Upgrade, Weak(id)) => Object(id),
                _ => return Err("invalid reference type".into()),
            }
        }
        Construct => {
            let dest = kind(f, a)?;
            if matches!(dest,Object(id) if m.hierarchy.get(id as usize).is_some_and(|h|h.abstract_type))
            {
                return Err("cannot construct an abstract type".into());
            }
            let layout = fields(dest)?;
            let args = list(b)?;
            if args.len() != layout.len() || c != 0 {
                return Err("invalid constructor".into());
            }
            charge(budget, args.len())?;
            for (&r, &ty) in args.iter().zip(layout) {
                expect(read(f, bits, r)?, ty)?;
                if ty.owned() {
                    loans.access(bits, r, true, budget)?;
                    clear(bits, r);
                }
            }
            dest
        }
        Field => {
            let ty = *fields(get(b)?)?
                .get(c as usize)
                .ok_or("invalid field index")?;
            if ty.owned() {
                if matches!(get(b)?, Object(_)) {
                    return Err("cannot move a buffer out of a shared object. Use clone or access it in place".into());
                }
                clear(bits, b);
            }
            ty
        }
        Update => {
            let ty = *fields(get(a)?)?
                .get(b as usize)
                .ok_or("invalid field index")?;
            expect(get(c)?, ty)?;
            if ty.owned() {
                loans.access(bits, c, true, budget)?;
                clear(bits, c);
            }
            return Ok(());
        }
        Drop => {
            if b != 0
                || c != 0
                || (!kind(f, a)?.owned() && !matches!(kind(f, a)?, Object(_) | Weak(_) | Sum(_)))
            {
                return Err("invalid drop".into());
            }
            // Conditional cleanup is safe even on a path that moved out.
            loans.access(bits, a, true, budget)?;
            clear(bits, a);
            return Ok(());
        }
        Take => {
            let k = get(b)?;
            if c != 0 || !k.owned() {
                return Err("invalid take".into());
            }
            loans.access(bits, b, true, budget)?;
            clear(bits, b);
            k
        }
        NewArray | NewText | CopyBuffer | Len | Get | Set | Push | Borrow | BorrowMut | Range
        | SumRange | ArraySum | Contains | Reverse | Sort => {
            let args = list(b)?;
            charge(budget, args.len())?;
            for &r in args {
                get(r)?;
            }
            let projected = if c == 0 {
                None
            } else {
                if !matches!(
                    code,
                    CopyBuffer | Len | Get | Set | Push | ArraySum | Contains | Reverse | Sort
                ) {
                    return Err("reserved buffer operand".into());
                }
                let source = get(*args.first().ok_or("missing struct source")?)?;
                let field = *fields(source)?
                    .get(c as usize - 1)
                    .ok_or("invalid buffer field")?;
                if !field.owned() {
                    return Err("expected an owned buffer field".into());
                }
                Some(field)
            };
            let ty = |i: usize| {
                let k = f.slots[args[i] as usize];
                if i == 0 {
                    projected.unwrap_or(k)
                } else {
                    k
                }
            };
            let result = match (code, args.len()) {
                (SumRange, 1 | 2) if args.iter().all(|&r| f.slots[r as usize] == Int) => Int,
                (Range, 1 | 2) if args.iter().all(|&r| f.slots[r as usize] == Int) => Array,
                (ArraySum, 1) => ty(0)
                    .element()
                    .filter(|k| k.width().is_some())
                    .ok_or("expected numeric array")?,
                (Contains, 2) if ty(0).element() == Some(ty(1)) => Bool,
                (Reverse | Sort, 1) if ty(0).writable_array() => Nil,
                (NewArray, _) => {
                    let dest = kind(f, a)?;
                    let element = dest
                        .element()
                        .filter(|_| dest.owned())
                        .ok_or("invalid array destination")?;
                    for &r in args {
                        expect(f.slots[r as usize], element)?;
                    }
                    dest
                }
                (NewText, 1) if ty(0) == Str => Text,
                (Borrow | BorrowMut, 1 | 3)
                    if args.len() == 1 || (ty(1) == Int && ty(2) == Int) =>
                {
                    ty(0)
                        .borrow(code == BorrowMut)
                        .ok_or("invalid view source")?
                }
                (CopyBuffer, 1) if matches!(ty(0), Text | TextSlice) => Text,
                (CopyBuffer, 1) => ty(0)
                    .element()
                    .and_then(Kind::array)
                    .ok_or("invalid clone source")?,
                (Len, 1)
                    if !matches!(ty(0), Task(_))
                        && !ty(0).scalar()
                        && ty(0).shape().is_none()
                        && ty(0).sum().is_none() =>
                {
                    Int
                }
                (Get, 2) if ty(1) == Int => ty(0).element().ok_or("invalid get source")?,
                (Set, 3)
                    if ty(0).writable_array() && ty(1) == Int && ty(0).element() == Some(ty(2)) =>
                {
                    Nil
                }
                (Push, 2) if ty(0) == Text && ty(1) == Str => Nil,
                (Push, 2) if ty(0).owned() && ty(0).element() == Some(ty(1)) => Nil,
                _ => return Err(format!("invalid {code:?} operands")),
            };
            if !matches!(code, NewArray | NewText) && ty(0).owned() {
                loans.access(
                    bits,
                    args[0],
                    matches!(code, Set | Push | BorrowMut | Sort | Reverse),
                    budget,
                )?;
            }
            result
        }
        Show => {
            if b != 0 || c != 0 {
                return Err("reserved show operands".into());
            }
            let args = list(a)?;
            charge(budget, args.len())?;
            for &r in args {
                if matches!(kind(f, r)?, Task(_)) {
                    return Err("await the task before showing its result".into());
                }
                if kind(f, r)?.shape().is_some() || kind(f, r)?.sum().is_some() {
                    return Err("show individual fields".into());
                }
                if kind(f, r)?.owned() {
                    loans.access(bits, r, false, budget)?;
                }
            }
            for &r in args {
                read(f, bits, r)?;
            }
            return Ok(());
        }
        Sleep => {
            if c != 0 {
                return Err("reserved sleep operand".into());
            }
            expect(get(b)?, Int)?;
            Nil
        }
        Yield => {
            if b != 0 || c != 0 {
                return Err("reserved yield operands".into());
            }
            Nil
        }
        Await => {
            if c != 0 {
                return Err("reserved await operand".into());
            }
            let result = get(b)?.task_result().ok_or("await requires a task")?;
            clear(bits, b);
            result
        }
        Spawn | Call | Invoke | Dispatch => {
            let (params, result) = if code == Dispatch {
                let table = m.dispatch.get(b as usize).ok_or("invalid dispatch table")?;
                (table.params.as_slice(), table.result)
            } else {
                let callee = m
                    .functions
                    .get(b as usize)
                    .filter(|_| b != 0)
                    .ok_or("invalid call target")?;
                (&callee.slots[..callee.arity as usize], callee.result)
            };
            let args = list(c)?;
            if args.len() != params.len() {
                return Err("call arity mismatch".into());
            }
            charge(budget, args.len())?;
            for (&r, &k) in args.iter().zip(params) {
                assign(m, read(f, bits, r)?, k)?;
                if k.owned() {
                    loans.access(bits, r, true, budget)?;
                    clear(bits, r);
                }
            }
            if code == Spawn {
                for &k in params.iter().chain([&result]) {
                    if k.task().is_none() {
                        return Err("spawn requires independent data. Pass scalars, strings or owned buffers and avoid capturing local variables".into());
                    }
                    if let Some(id) = k.sum() {
                        let cases = &m.sums[id as usize];
                        charge(budget, cases.len())?;
                        for case in cases {
                            if let Kind::Record(id) = case {
                                // Flat value records such as HTTP.Response only
                                // share immutable values between tasks.
                                let fields = &m.shapes[*id as usize];
                                charge(budget, fields.len())?;
                                if fields.iter().all(|field| field.task().is_some()) {
                                    continue;
                                }
                            }
                            if case.shape().is_some() {
                                return Err("a task cannot share references through an enum".into());
                            }
                        }
                    }
                }
            }
            if code == Invoke {
                let &receiver = args.first().ok_or("missing receiver")?;
                if !matches!(kind(f, receiver)?, Record(_) | Resource(_)) {
                    return Err("invalid receiver".into());
                }
                mark(bits, receiver);
            }
            if code == Spawn {
                result.task().ok_or("invalid task result")?
            } else {
                result
            }
        }
        Cast => {
            let dest = kind(f, a)?;
            if c != 0 || get(b)?.width().is_none() || dest.width().is_none() {
                return Err("invalid numeric cast".into());
            }
            dest
        }
        NegN => {
            let k = get(b)?;
            if c != 0 || !k.extended() || k.unsigned() {
                return Err("invalid numeric negation".into());
            }
            k
        }
        AddN | SubN | MulN | DivN | RemN | LtN | LeN | GtN | GeN => {
            let k = get(b)?;
            if !k.extended() || get(c)? != k {
                return Err("invalid numeric operands".into());
            }
            if matches!(code, LtN | LeN | GtN | GeN) {
                Bool
            } else {
                k
            }
        }
        Const | Move | ToFloat | NegI | NegF | Not => {
            if c != 0 {
                return Err("reserved unary operand".into());
            }
            match code {
                Const => m
                    .constants
                    .get(b as usize)
                    .ok_or("invalid constant")?
                    .kind(),
                Move if get(b)?.scalar() => get(b)?,
                Move => return Err("cannot copy a collection with Move".into()),
                ToFloat => {
                    expect(get(b)?, Int)?;
                    Float
                }
                NegI => {
                    expect(get(b)?, Int)?;
                    Int
                }
                NegF => {
                    expect(get(b)?, Float)?;
                    Float
                }
                Not => {
                    expect(get(b)?, Bool)?;
                    Bool
                }
                _ => unreachable!(),
            }
        }
        Eq | Ne => {
            let (x, y) = (get(b)?, get(c)?);
            let identity = matches!((x,y),(Object(a),Object(b)) if m.subtype(a,b)||m.subtype(b,a));
            if !identity
                && (!x.scalar()
                    || !y.scalar()
                    || x.shape().is_some()
                    || y.shape().is_some()
                    || x.sum().is_some()
                    || y.sum().is_some())
            {
                return Err("cannot compare collections".into());
            }
            Bool
        }
        _ => {
            let (input, output) = match code {
                AddI | SubI | MulI | DivI | RemI => (Int, Int),
                AddF | SubF | MulF | DivF | RemF => (Float, Float),
                Concat => (Str, Str),
                LtI | LeI | GtI | GeI => (Int, Bool),
                LtF | LeF | GtF | GeF => (Float, Bool),
                _ => return Err("unsupported binary instruction".into()),
            };
            expect(get(b)?, input)?;
            expect(get(c)?, input)?;
            output
        }
    };
    assign(m, result, kind(f, a)?)?;
    if result.owned() {
        loans.access(bits, a, true, budget)?;
    }
    mark(bits, a);
    Ok(())
}

// Entry contains only parameters. A join keeps the intersection of its
// predecessors. Sets only shrink after first discovery. Recheck loops
// whenever a back edge removes a definitely initialized slot.
fn check_function(
    m: &Module,
    f: &Function,
    method: bool,
    budget: &mut usize,
    explain: impl Fn(usize, usize, String) -> String,
) -> Result<(), String> {
    let n = f.blocks.len();
    let words = f.slots.len().div_ceil(64);
    if words * n > 2_000_000 {
        return Err("verification state limit exceeded".into());
    }
    let loans = Loans::collect(f)?;
    let mut inputs = vec![None; n];
    let mut initial = vec![0; words];
    for r in 0..f.arity {
        mark(&mut initial, r);
    }
    inputs[0] = Some(initial);
    let mut queue = VecDeque::from([0usize]);
    let mut queued = vec![false; n];
    let mut bits = Vec::new();
    while let Some(index) = queue.pop_front() {
        queued[index] = false;
        let block = &f.blocks[index];
        charge(budget, block.ops.len() + 3 * words + 1)?;
        bits.clone_from(inputs[index].as_ref().unwrap());
        if block.param != NONE {
            if !kind(f, block.param)?.scalar() {
                return Err("collection block argument".into());
            }
            mark(&mut bits, block.param);
        }
        for (ip, &op) in block.ops.iter().enumerate() {
            instruction(m, &loans, f, op, &mut bits, budget).map_err(|e| {
                format!("block {index} instruction {ip}: {}", explain(index, ip, e))
            })?;
        }
        let edges = match block.end {
            End::Return(r) => {
                let ty = if r == NONE {
                    Kind::Nil
                } else {
                    read(f, &bits, r)?
                };
                assign(m, ty, f.result)?;
                if method {
                    let receiver =
                        read(f, &bits, 0).map_err(|_| "method must leave self initialized")?;
                    if receiver.owned() && r == 0 {
                        return Err("cannot move self out of a method".into());
                    }
                }
                continue;
            }
            End::Jump(e) => [Some(e), None],
            End::Branch(r, y, n) => {
                expect(read(f, &bits, r)?, Kind::Bool)?;
                [Some(y), Some(n)]
            }
        };
        for e in edges.into_iter().flatten() {
            let target = e.target as usize;
            let next = f
                .blocks
                .get(target)
                .filter(|_| target != 0)
                .ok_or("bad jump target")?;
            match (next.param, e.value) {
                (NONE, NONE) => {}
                (NONE, _) | (_, NONE) => return Err("missing or unexpected edge argument".into()),
                (dst, src) => expect(read(f, &bits, src)?, kind(f, dst)?)?,
            }
            let mut changed = false;
            if let Some(old) = &mut inputs[target] {
                for (word, &new) in old.iter_mut().zip(&bits) {
                    changed |= *word & !new != 0;
                    *word &= new;
                }
            } else {
                inputs[target] = Some(bits.clone());
                changed = true;
            }
            if changed && !queued[target] {
                queued[target] = true;
                queue.push_back(target);
            }
        }
    }
    if inputs.contains(&None) {
        return Err("unreachable bytecode block".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block(ops: Vec<Op>, end: End) -> Block {
        Block {
            param: NONE,
            ops,
            end,
        }
    }
    fn edge(target: Id) -> Edge {
        Edge {
            target,
            value: NONE,
        }
    }
    fn fixture() -> Module {
        Module {
            sums: vec![],
            dispatch: vec![],
            hierarchy: vec![],
            shapes: vec![],
            constants: vec![Value::Bool(true), Value::Int(1)],
            functions: vec![Function {
                name: "entry".into(),
                arity: 0,
                result: Kind::Nil,
                slots: vec![Kind::Bool, Kind::Int, Kind::Nil],
                lists: vec![vec![1]],
                blocks: vec![
                    block(
                        vec![Op {
                            code: Code::Const,
                            a: 0,
                            b: 0,
                            c: 0,
                        }],
                        End::Branch(0, edge(1), edge(2)),
                    ),
                    block(
                        vec![Op {
                            code: Code::Const,
                            a: 1,
                            b: 1,
                            c: 0,
                        }],
                        End::Jump(edge(3)),
                    ),
                    block(
                        vec![Op {
                            code: Code::Const,
                            a: 1,
                            b: 1,
                            c: 0,
                        }],
                        End::Jump(edge(3)),
                    ),
                    block(
                        vec![Op {
                            code: Code::Show,
                            a: 0,
                            b: 0,
                            c: 0,
                        }],
                        End::Return(NONE),
                    ),
                ],
            }],
        }
    }
    fn invalid(m: Module, reason: &str) {
        let bytes = encode(&m).unwrap();
        let err = verify(decode(&bytes).unwrap())
            .err()
            .expect("accepted invalid code");
        assert!(err.contains(reason), "{err}");
    }
    #[test]
    fn checks_both_paths() {
        verify(fixture()).unwrap();
        let mut m = fixture();
        m.functions[0].blocks[2].ops.clear();
        invalid(m, "uninitialized");
        let mut m = fixture();
        m.functions[0].blocks[2].end = End::Jump(edge(99));
        invalid(m, "bad jump");
    }
    #[test]
    fn checks_slots_and_signatures() {
        let mut m = fixture();
        m.functions[0].blocks[0].ops[0].a = NONE;
        invalid(m, "invalid slot");
        let mut m = fixture();
        m.functions.push(Function {
            name: "f".into(),
            arity: 1,
            result: Kind::Nil,
            slots: vec![Kind::Bool],
            lists: vec![],
            blocks: vec![block(vec![], End::Return(NONE))],
        });
        m.functions[0].blocks[3].ops[0] = Op {
            code: Code::Call,
            a: 2,
            b: 1,
            c: 0,
        };
        invalid(m, "expected Bool");
        let mut m = fixture();
        m.functions[0].blocks[3].end = End::Return(1);
        invalid(m, "expected Nil");
    }
}
