//! Iterative execution with a single slot stack. No instruction holds a
//! reference into the stack across a resize, and calls never recurse in Rust.
mod buffer;
pub(crate) mod profile;
mod standard;
mod sum;
mod tasks;
use crate::{format::*, number::Number, Verified};
use std::{fmt::Write as _, io::Write};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub frames: usize,
    pub slots: usize,
    pub fuel: u64,
    pub output_bytes: usize,
    pub string_bytes: usize,
    pub buffer_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            frames: 4096,
            slots: 1_048_576,
            fuel: 100_000_000,
            output_bytes: 16 * 1024 * 1024,
            buffer_bytes: 64 * 1024 * 1024,
            string_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Frame {
    function: usize,
    base: usize,
    block: usize,
    ip: usize,
}

fn show_element(line: &mut String, value: &Value) {
    match value {
        Value::Fixed(v) => write!(line, "{v}").unwrap(),
        Value::Int(v) => write!(line, "{v}").unwrap(),
        Value::Float(v) => write!(line, "{v}").unwrap(),
        Value::Char(ch) => line.push(*ch),
        Value::Bool(v) => line.push_str(if *v { "true" } else { "false" }),
        _ => unreachable!("verified scalar element"),
    }
}

fn show(
    line: &mut String,
    args: &[Id],
    slots: &[Value],
    remaining: &mut usize,
    out: &mut impl Write,
) -> Result<(), String> {
    line.clear();
    let error = "output limit exceeded";
    for &r in args {
        match &slots[r as usize] {
            Value::Nil => line.push_str("nil"),
            Value::Owned(_) | Value::Slice(_) => match buffer::contents(slots, r, 0) {
                values @ (buffer::Contents::Array(_) | buffer::Contents::Packed(..)) => {
                    line.push('[');
                    for i in 0..values.len() {
                        if i > 0 {
                            line.push_str(", ");
                        }
                        show_element(line, &values.get(i)?);
                        if line.len() >= *remaining {
                            return Err(error.into());
                        }
                    }
                    line.push(']');
                }
                buffer::Contents::Text(s) => {
                    if s.len() >= remaining.saturating_sub(line.len()) {
                        return Err(error.into());
                    }
                    line.push_str(s);
                }
            },
            Value::Json(v) => write!(line, "{v}").unwrap(),
            Value::Str(v) => {
                if v.len() >= remaining.saturating_sub(line.len()) {
                    return Err(error.into());
                }
                line.push_str(v);
            }
            value => show_element(line, value),
        }
        if line.len() >= *remaining {
            return Err(error.into());
        }
    }
    line.push('\n');
    *remaining = remaining.checked_sub(line.len()).ok_or(error)?;
    out.write_all(line.as_bytes()).map_err(|e| e.to_string())
}

fn fixed(value: &Value) -> Number {
    match value {
        Value::Fixed(n) => *n,
        _ => unreachable!("verified fixed-width number"),
    }
}

// A scalar destination is either uninitialized (Nil) or already holds
// this scalar. Keep the hot update independent of resource drop glue.
#[inline]
fn store_int(slot: &mut Value, n: i64) {
    match slot {
        Value::Int(old) => *old = n,
        Value::Nil => *slot = Value::Int(n),
        _ => unreachable!("verified integer slot"),
    }
}

#[inline]
fn store_bool(slot: &mut Value, v: bool) {
    match slot {
        Value::Bool(old) => *old = v,
        Value::Nil => *slot = Value::Bool(v),
        _ => unreachable!("verified bool slot"),
    }
}

fn checked(n: Option<i64>) -> Result<Value, String> {
    n.map(Value::Int).ok_or_else(|| "integer overflow".into())
}

#[inline]
fn integer(v: &Value) -> i64 {
    let Value::Int(n) = v else {
        unreachable!("verified int")
    };
    *n
}
#[inline]
fn float(v: &Value) -> f64 {
    let Value::Float(n) = v else {
        unreachable!("verified float")
    };
    *n
}
#[inline]
fn boolean(v: &Value) -> bool {
    let Value::Bool(n) = v else {
        unreachable!("verified bool")
    };
    *n
}

pub fn execute(program: &Verified, limits: Limits, out: &mut impl Write) -> Result<(), String> {
    // SAFETY: an empty grant list denies all native packages.
    unsafe { execute_with_trust(program, limits, out, &[]) }
}

/// Explicitly allow only the given trusted native package manifests.
/// Adapters and their dependencies run with all host process privileges.
///
/// # Safety
/// The caller must trust the manifests, loader environment and dependencies.
/// All approved libraries must be safe to load and unload, obey ABI v1 for
/// every verified input, and never retain pointers or unwind through TVM.
pub unsafe fn execute_with_trust(
    program: &Verified,
    mut limits: Limits,
    out: &mut impl Write,
    grants: &[std::path::PathBuf],
) -> Result<(), String> {
    let bindings = crate::native::Bindings::load(program.module(), grants)?;
    execute_bound(program, &mut limits, out, bindings, false, &mut ())
}

pub(crate) fn execute_bound(
    program: &Verified,
    limits: &mut Limits,
    out: &mut impl Write,
    mut bindings: crate::native::Bindings,
    host_io: bool,
    trace: &mut impl profile::Trace,
) -> Result<(), String> {
    let mut active = tasks::Stack::default();
    let result = dispatch(
        program.module(),
        limits,
        out,
        &mut active,
        &mut bindings,
        host_io,
        trace,
    );
    let pc = active.pc;
    result.map_err(|reason| {
        format!(
            "function {} block {} instruction {}: {reason}",
            pc.function,
            pc.block,
            pc.ip.saturating_sub(1)
        )
    })
}

fn dispatch(
    m: &Module,
    limits: &mut Limits,
    out: &mut impl Write,
    active: &mut tasks::Stack,
    bindings: &mut crate::native::Bindings,
    host_io: bool,
    trace: &mut impl profile::Trace,
) -> Result<(), String> {
    use Code::*;
    use Value::{Bool, Float, Nil, Object, Record, Str};
    let size = m.functions[0].slots.len();
    if limits.frames == 0 || size > limits.slots {
        return Err("entry frame exceeds limits".into());
    }
    // Charge all suspended and runnable stacks against one set of limits.
    limits.frames -= 1;
    limits.slots -= size;
    trace.enter(0, limits);
    active.slots = vec![Nil; size];
    let mut scheduler = tasks::Scheduler::default();
    let mut host = standard::host::Host::default();
    let mut line = String::new();
    'dispatch: loop {
        scheduler.tick(active, limits.fuel);
        let tasks::Stack {
            pc,
            slots,
            callers,
            reply,
            ..
        } = active;
        let f = &m.functions[pc.function];
        let block = &f.blocks[pc.block];
        if reply.is_none() {
            trace.block(*pc);
        }
        while pc.ip < block.ops.len() {
            let Op { code, a, b, c } = block.ops[pc.ip];
            if reply.is_none() {
                trace.op(*pc, Some(code));
            }
            pc.ip += 1;
            limits.fuel = limits
                .fuel
                .checked_sub(1)
                .ok_or("instruction limit exceeded")?;
            let frame = &mut slots[pc.base..];
            // Operands may be pool indices or slots. Only the selected arm
            // indexes the relevant table.
            let left = || &frame[b as usize];
            let right = || &frame[c as usize];
            let value = match code {
                Service if b >= 80 => {
                    if !host_io {
                        return Err("host networking and database access are disabled".into());
                    }
                    let result = if let Some(done) = reply.take() {
                        *done
                    } else if scheduler.io_full() {
                        Err("too many concurrent I/O operations".into())
                    } else {
                        let service =
                            crate::standard::Service::decode(b).expect("verified service");
                        match host.start(service, frame, limits) {
                            Ok(job) => match scheduler.submit(job, active, limits.fuel) {
                                Ok(()) => continue 'dispatch,
                                Err(e) => Err(e),
                            },
                            Err(e) => Err(e),
                        }
                    };
                    let kind = m.functions[active.pc.function].result;
                    let value = host.finish(result, kind, limits)?;
                    active.slots[active.pc.base + a as usize] = value;
                    continue 'dispatch;
                }
                Service => standard::invoke(b, f, frame, limits, out, host_io)?,
                Native => {
                    let (tag, value) = bindings.invoke(pc.function, f, frame, limits)?;
                    if f.result.sum().is_some() {
                        sum::pack(f.result, tag, value, limits)?
                    } else {
                        value
                    }
                }
                Pack => {
                    let value = if b == NONE {
                        Nil
                    } else {
                        buffer::transfer(&mut frame[b as usize])
                    };
                    sum::pack(f.slots[a as usize], c, value, limits)?
                }
                IsCase => Bool(sum::tag(left()) == c),
                Unpack => {
                    if sum::tag(left()) != c {
                        return Err("variant payload tag mismatch".into());
                    }
                    sum::unpack(
                        buffer::transfer(&mut frame[b as usize]),
                        f.slots[a as usize],
                    )
                }
                Const => match &m.constants[b as usize] {
                    Value::Int(n) => {
                        store_int(&mut frame[a as usize], *n);
                        continue;
                    }
                    Bool(v) => {
                        store_bool(&mut frame[a as usize], *v);
                        continue;
                    }
                    v => v.clone(),
                },
                Move => left().clone(),
                Take => buffer::transfer(&mut frame[b as usize]),
                Drop => Nil,
                Downgrade | Alive | Upgrade => {
                    let value = &frame[f.lists[b as usize][0] as usize];
                    match (code, value) {
                        (Downgrade, Object(id, fields)) => {
                            Value::Weak(*id, WeakObject(std::rc::Rc::downgrade(&fields.0)))
                        }
                        (Alive, Value::Weak(_, weak)) => Bool(weak.0.strong_count() != 0),
                        (Upgrade, Value::Weak(id, weak)) => Object(
                            *id,
                            ObjectFields(weak.0.upgrade().ok_or("expired weak reference")?),
                        ),
                        _ => unreachable!("verified reference operation"),
                    }
                }
                Construct if matches!(f.slots[a as usize], Kind::Object(_)) => {
                    let args = &f.lists[b as usize];
                    // Charge the reference counts even for an empty class.
                    buffer::charge(
                        limits,
                        2 * std::mem::size_of::<usize>()
                            + args.len() * std::mem::size_of::<std::cell::Cell<Value>>(),
                    )?;
                    let fields = args
                        .iter()
                        .map(|&r| std::cell::Cell::new(buffer::transfer(&mut frame[r as usize])))
                        .collect();
                    Object(f.slots[a as usize].shape().unwrap(), ObjectFields(fields))
                }
                Construct => {
                    let args = &f.lists[b as usize];
                    buffer::charge(limits, args.len() * std::mem::size_of::<Value>())?;
                    let fields = args
                        .iter()
                        .map(|&r| buffer::transfer(&mut frame[r as usize]))
                        .collect();
                    Value::Record(f.slots[a as usize], fields)
                }
                Field if f.slots[a as usize].owned() => {
                    let Value::Record(_, mut fields) = buffer::transfer(&mut frame[b as usize])
                    else {
                        unreachable!()
                    };
                    let fields = std::rc::Rc::get_mut(&mut fields).expect("unique resource");
                    std::mem::replace(&mut fields[c as usize], Nil)
                }
                Field => match left() {
                    Object(_, fields) => {
                        // Field is verified copyable. No user code runs while
                        // the value is out of the cell.
                        let cell = &fields.0[c as usize];
                        let value = cell.replace(Nil);
                        cell.set(value.clone());
                        value
                    }
                    Record(_, fields) => fields[c as usize].clone(),
                    _ => unreachable!(),
                },
                Update => {
                    let value = buffer::transfer(&mut frame[c as usize]);
                    if let Object(_, fields) = &frame[a as usize] {
                        fields.0[b as usize].set(value);
                        continue;
                    }
                    let Value::Record(_, fields) = &mut frame[a as usize] else {
                        unreachable!()
                    };
                    if std::rc::Rc::strong_count(fields) > 1 {
                        buffer::charge(limits, std::mem::size_of_val(&**fields))?;
                    }
                    std::rc::Rc::make_mut(fields)[b as usize] = value;
                    continue;
                }
                NewArray | NewText | CopyBuffer | Len | Get | Set | Push | Borrow | BorrowMut
                | Range | SumRange | ArraySum | Contains | Reverse | Sort => {
                    let args = &f.lists[b as usize];
                    limits.fuel = limits
                        .fuel
                        .checked_sub(args.len() as u64)
                        .ok_or("instruction limit exceeded")?;
                    if c != 0 && matches!(frame[args[0] as usize], Object(..)) {
                        // The verifier permits only non-escaping operations on a
                        // projected buffer. No Tara call can observe this swap.
                        let r = args[0] as usize;
                        let object = std::mem::replace(&mut frame[r], Nil);
                        let Object(_, fields) = &object else {
                            unreachable!()
                        };
                        let field = &fields.0[c as usize - 1];
                        frame[r] = field.replace(Nil);
                        let result =
                            buffer::operate(code, f.slots[a as usize], frame, args, 0, limits);
                        field.replace(std::mem::replace(&mut frame[r], Nil));
                        frame[r] = object;
                        result?
                    } else {
                        buffer::operate(code, f.slots[a as usize], frame, args, c, limits)?
                    }
                }
                Cast => {
                    let n = match left() {
                        Value::Int(x) => Number::from_int(*x),
                        Value::Float(x) => Number::float(*x),
                        other => fixed(other),
                    }
                    .cast(f.slots[a as usize])?;
                    match n.kind() {
                        Kind::Int => Value::Int(n.signed() as i64),
                        Kind::Float => Float(n.real().unwrap()),
                        _ => Value::Fixed(n),
                    }
                }
                NegN => Value::Fixed(fixed(left()).negate()?),
                AddN | SubN | MulN | DivN | RemN => {
                    Value::Fixed(fixed(left()).arithmetic(code, fixed(right()))?)
                }
                LtN | LeN | GtN | GeN => Bool(fixed(left()).compare(code, fixed(right()))),
                ToFloat => Float(integer(left()) as f64),
                NegI => checked(integer(left()).checked_neg())?,
                NegF => Float(-float(left())),
                Not => Bool(!boolean(left())),
                AddI | SubI | MulI => {
                    let (x, y) = (integer(left()), integer(right()));
                    let n = match code {
                        AddI => x.checked_add(y),
                        SubI => x.checked_sub(y),
                        _ => x.checked_mul(y),
                    }
                    .ok_or("integer overflow")?;
                    store_int(&mut frame[a as usize], n);
                    continue;
                }
                DivI => {
                    if integer(right()) == 0 {
                        return Err("integer division by zero".into());
                    }
                    checked(integer(left()).checked_div(integer(right())))?
                }
                RemI => {
                    if integer(right()) == 0 {
                        return Err("modulo by zero".into());
                    }
                    checked(integer(left()).checked_rem(integer(right())))?
                }
                AddF => Float(float(left()) + float(right())),
                SubF => Float(float(left()) - float(right())),
                MulF => Float(float(left()) * float(right())),
                DivF => {
                    if float(right()) == 0.0 {
                        return Err("float division by zero".into());
                    }
                    Float(float(left()) / float(right()))
                }
                RemF => {
                    if float(right()) == 0.0 {
                        return Err("modulo by zero".into());
                    }
                    Float(float(left()) % float(right()))
                }
                Concat => {
                    let (Str(x), Str(y)) = (left(), right()) else {
                        unreachable!("verified strings")
                    };
                    let len = x
                        .len()
                        .checked_add(y.len())
                        .ok_or("string limit exceeded")?;
                    limits.string_bytes = limits
                        .string_bytes
                        .checked_sub(len)
                        .ok_or("string limit exceeded")?;
                    let mut s = String::with_capacity(len);
                    s.push_str(x);
                    s.push_str(y);
                    Str(s.into())
                }
                Eq | Ne => {
                    let equal = match (left(), right()) {
                        (Value::Fixed(a), Value::Fixed(b))
                            if a.kind() == Kind::F32 && b.kind() == Kind::F32 =>
                        {
                            a.real() == b.real()
                        }
                        (x, y) => x == y,
                    };
                    Bool(equal == (code == Eq))
                }

                LtI | LeI | GtI | GeI => {
                    let (x, y) = (integer(left()), integer(right()));
                    let v = match code {
                        LtI => x < y,
                        LeI => x <= y,
                        GtI => x > y,
                        _ => x >= y,
                    };
                    store_bool(&mut frame[a as usize], v);
                    continue;
                }
                LtF => Bool(float(left()) < float(right())),
                LeF => Bool(float(left()) <= float(right())),
                GtF => Bool(float(left()) > float(right())),
                GeF => Bool(float(left()) >= float(right())),
                Show => {
                    let args = &f.lists[a as usize];
                    limits.fuel = limits
                        .fuel
                        .checked_sub(args.len() as u64)
                        .ok_or("instruction limit exceeded")?;
                    show(&mut line, args, frame, &mut limits.output_bytes, out)?;
                    continue;
                }
                Sleep => {
                    let ms = integer(left());
                    frame[a as usize] = Nil;
                    if ms > 0 && !host_io {
                        return Err("host timers are disabled".into());
                    }
                    scheduler.sleep(active, ms, limits)?;
                    continue 'dispatch;
                }
                Yield => {
                    frame[a as usize] = Nil;
                    scheduler.rotate(active, limits.fuel);
                    continue 'dispatch;
                }
                Await => {
                    scheduler.join(active, a, b, limits.fuel)?;
                    continue 'dispatch;
                }
                Spawn | Call | Invoke | Dispatch => {
                    if limits.frames == 0 {
                        return Err("frame limit exceeded".into());
                    }
                    let args = &f.lists[c as usize];
                    let b = if code == Dispatch {
                        let Object(id, _) = frame[args[0] as usize] else {
                            unreachable!("verified receiver")
                        };
                        let targets = &m.dispatch[b as usize].targets;
                        let index = targets
                            .binary_search_by_key(&id, |entry| entry.0)
                            .expect("verified dispatch coverage");
                        targets[index].1
                    } else {
                        b
                    };
                    let target = &m.functions[b as usize];
                    let base = slots.len();
                    let size = target.slots.len();
                    if size > limits.slots {
                        return Err("slot limit exceeded".into());
                    }
                    limits.fuel = limits
                        .fuel
                        .checked_sub(size as u64)
                        .ok_or("instruction limit exceeded")?;
                    limits.frames -= 1;
                    limits.slots -= size;
                    trace.enter(b as usize, limits);
                    if code == Spawn {
                        let handle = scheduler.spawn(
                            b,
                            &mut slots[pc.base..],
                            args,
                            size,
                            f.slots[a as usize],
                            limits.fuel,
                        );
                        slots[pc.base + a as usize] = handle;
                        continue;
                    }
                    slots.reserve(size);
                    let receiver = (code == Invoke).then(|| args[0]);
                    for &arg in args {
                        let value = buffer::transfer(&mut slots[pc.base + arg as usize]);
                        slots.push(value);
                    }
                    // Preserve repeated copyable arguments such as p.add(p).
                    // Release the caller's reference only after staging them all.
                    if let Some(r) = receiver {
                        slots[pc.base + r as usize] = Nil;
                    }
                    slots.resize(base + size, Nil);
                    callers.push((*pc, a, receiver));
                    *pc = Frame {
                        function: b as usize,
                        base,
                        ..Frame::default()
                    };
                    continue 'dispatch;
                }
            };
            frame[a as usize] = value;
        }
        trace.op(*pc, None);
        pc.ip += 1;
        limits.fuel = limits
            .fuel
            .checked_sub(1)
            .ok_or("instruction limit exceeded")?;
        let edge = match block.end {
            End::Jump(e) => e,
            End::Branch(r, yes, no) => {
                if boolean(&slots[pc.base + r as usize]) {
                    yes
                } else {
                    no
                }
            }
            End::Return(r) => {
                limits.frames += 1;
                limits.slots += f.slots.len();
                let Some((caller, dst, receiver)) = callers.pop() else {
                    if scheduler.finish(active, r, limits.fuel)? {
                        continue 'dispatch;
                    }
                    return Ok(());
                };
                if let Some(slot) = receiver {
                    // Returning copyable self leaves a second copy in the caller.
                    let value = if r == 0 {
                        slots[pc.base].clone()
                    } else {
                        std::mem::replace(&mut slots[pc.base], Nil)
                    };
                    slots[caller.base + slot as usize] = value;
                }
                let result = if r == NONE {
                    Nil
                } else {
                    std::mem::replace(&mut slots[pc.base + r as usize], Nil)
                };
                slots.truncate(pc.base);
                *pc = caller;
                slots[pc.base + dst as usize] = result;
                continue;
            }
        };
        pc.block = edge.target as usize;
        pc.ip = 0;
        if edge.value != NONE {
            let dst = f.blocks[pc.block].param;
            slots[pc.base + dst as usize] = slots[pc.base + edge.value as usize].clone();
        }
    }
}
