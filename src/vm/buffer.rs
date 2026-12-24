//! Buffer access is frame-local. Transfer moves the descriptor, and only
//! CopyBuffer duplicates elements. No references survive a stack resize.
use super::*;
mod algorithms;

pub(super) fn transfer(value: &mut Value) -> Value {
    if value.kind().owned() {
        std::mem::replace(value, Value::Nil)
    } else {
        value.clone()
    }
}

pub(super) enum Contents<'a> {
    Array(&'a [i64]),
    Packed(Kind, &'a [u8]),
    Text(&'a str),
}

impl Contents<'_> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Array(v) => v.len(),
            Self::Packed(k, bytes) => bytes.len() / k.element_width().unwrap(),
            Self::Text(s) => s.len(),
        }
    }
    pub(super) fn get(&self, i: usize) -> Result<Value, String> {
        // Check in element units before scaling an arbitrary user index.
        if i >= self.len() {
            return Err("index out of bounds".into());
        }
        Ok(match self {
            Self::Array(v) => Value::Int(v[i]),
            Self::Packed(k, bytes) => {
                let width = k.element_width().unwrap();
                let src = &bytes[i * width..(i + 1) * width];
                match k {
                    Kind::Bool => Value::Bool(src[0] != 0),
                    Kind::Char => Value::Char(
                        char::from_u32(u32::from_le_bytes(src.try_into().unwrap())).unwrap(),
                    ),
                    Kind::Float => Value::Float(f64::from_le_bytes(src.try_into().unwrap())),
                    _ => Value::Fixed(Number::decode(*k, src)?),
                }
            }
            Self::Text(_) => unreachable!("verified array"),
        })
    }
}

// Each value occupies exactly one element, without a per-element type tag.
// Only verified scalar values enter this buffer, never untrusted byte strings.
fn store(dst: &mut [u8], value: &Value) {
    match value {
        Value::Fixed(n) => dst.copy_from_slice(n.bytes()),
        Value::Float(n) => dst.copy_from_slice(&n.to_le_bytes()),
        Value::Bool(b) => dst[0] = u8::from(*b),
        Value::Char(c) => dst.copy_from_slice(&(*c as u32).to_le_bytes()),
        _ => unreachable!("verified packed element"),
    }
}

pub(super) fn contents(frame: &[Value], r: Id, field: Id) -> Contents<'_> {
    if let Value::Slice(v) = &frame[r as usize] {
        let range = v.start as usize..v.end as usize;
        let Value::Owned(buf) = &frame[v.owner as usize] else {
            unreachable!("verified loan")
        };
        return match &**buf {
            Buffer::Array(a) => Contents::Array(&a[range]),
            Buffer::Packed(p) => {
                let width = p.element.element_width().unwrap();
                Contents::Packed(p.element, &p.bytes[range.start * width..range.end * width])
            }
            Buffer::Text(s) => Contents::Text(&s[range]),
        };
    }
    let value = match &frame[r as usize] {
        Value::Record(_, fields) => &fields[field as usize - 1],
        value => value,
    };
    let Value::Owned(buf) = value else {
        unreachable!("verified owner")
    };
    match &**buf {
        Buffer::Array(v) => Contents::Array(v),
        Buffer::Packed(p) => Contents::Packed(p.element, &p.bytes),
        Buffer::Text(s) => Contents::Text(s),
    }
}

fn owner(frame: &mut [Value], r: Id, field: Id) -> &mut Buffer {
    let value = match &mut frame[r as usize] {
        Value::Record(_, fields) => {
            &mut std::rc::Rc::get_mut(fields).expect("unique resource")[field as usize - 1]
        }
        value => value,
    };
    let Value::Owned(buf) = value else {
        unreachable!("verified owner")
    };
    buf
}

pub(super) fn charge(limits: &mut Limits, bytes: usize) -> Result<(), String> {
    limits.buffer_bytes = limits
        .buffer_bytes
        .checked_sub(bytes)
        .ok_or("buffer limit exceeded")?;
    Ok(())
}

fn index(v: &Value) -> Result<usize, String> {
    usize::try_from(integer(v)).map_err(|_| "index out of bounds".into())
}

// The most negative prefix ends at zero. Check it separately so
// cancellation never hides an overflow from the ordinary left fold.
// The two triangular products fit i128 for all i64 endpoints.
fn sum_range(start: i64, end: i64) -> Option<i64> {
    if start >= end {
        return Some(0);
    }
    let triangle = |n: i128| n * (n - 1) / 2;
    let (a, b) = (i128::from(start), i128::from(end));
    let first = triangle(a);
    if a < 0 && b > 0 {
        i64::try_from(-first).ok()?;
    }
    i64::try_from(triangle(b) - first).ok()
}

pub(super) fn operate(
    code: Code,
    dest: Kind,
    frame: &mut [Value],
    args: &[Id],
    field: Id,
    limits: &mut Limits,
) -> Result<Value, String> {
    use Code::*;
    use Value::*;
    let arg = |i: usize| &frame[args[i] as usize];
    let data = match code {
        Range | SumRange => {
            let (start, end) = if args.len() == 1 {
                (0, integer(arg(0)))
            } else {
                (integer(arg(0)), integer(arg(1)))
            };
            if code == SumRange {
                return sum_range(start, end)
                    .map(Value::Int)
                    .ok_or_else(|| "integer overflow".into());
            }
            let len = if start >= end { 0 } else { start.abs_diff(end) };
            let bytes = usize::try_from(len)
                .ok()
                .and_then(|n| n.checked_mul(8))
                .ok_or("range too large")?;
            charge(limits, bytes)?;
            limits.fuel = limits
                .fuel
                .checked_sub(len)
                .ok_or("instruction limit exceeded")?;
            Buffer::Array((start..end).collect())
        }
        ArraySum | Contains | Sort | Reverse => {
            return algorithms::operate(code, frame, args, field, limits)
        }
        NewArray => {
            let element = dest.element().unwrap();
            let width = element.element_width().unwrap();
            let size = args.len() * width; // list count is u16
            charge(limits, size)?;
            if element == Kind::Int {
                Buffer::Array(args.iter().map(|&r| integer(&frame[r as usize])).collect())
            } else {
                let mut bytes = vec![0; size];
                for (dst, &r) in bytes.chunks_exact_mut(width).zip(args) {
                    store(dst, &frame[r as usize]);
                }
                Buffer::Packed(Packed { element, bytes })
            }
        }
        NewText => {
            let Str(s) = arg(0) else { unreachable!() };
            charge(limits, s.len())?;
            Buffer::Text(s.to_string())
        }
        Borrow | BorrowMut => {
            let source = contents(frame, args[0], field);
            let (start, end) = if args.len() == 1 {
                (0, source.len())
            } else {
                (index(arg(1))?, index(arg(2))?)
            };
            if start > end || end > source.len() {
                return Err("slice out of bounds".into());
            }
            if let Contents::Text(s) = source {
                if !s.is_char_boundary(start) || !s.is_char_boundary(end) {
                    return Err("invalid UTF-8 boundary".into());
                }
            }
            return Ok(Slice(View {
                owner: args[0],
                start: start as u32,
                end: u32::try_from(end).map_err(|_| "slice too large")?,
                kind: dest,
            }));
        }
        CopyBuffer => match contents(frame, args[0], field) {
            Contents::Array(v) => {
                charge(limits, v.len() * 8)?;
                Buffer::Array(v.to_vec())
            }
            Contents::Packed(element, bytes) => {
                charge(limits, bytes.len())?;
                Buffer::Packed(Packed {
                    element,
                    bytes: bytes.to_vec(),
                })
            }
            Contents::Text(s) => {
                charge(limits, s.len())?;
                Buffer::Text(s.to_owned())
            }
        },
        Len => return Ok(Int(contents(frame, args[0], field).len() as i64)),
        Get => return contents(frame, args[0], field).get(index(arg(1))?),
        Set => {
            let i = index(arg(1))?;
            let value = arg(2).clone();
            let (r, i) = match arg(0) {
                Slice(v) => {
                    if i >= (v.end - v.start) as usize {
                        return Err("index out of bounds".into());
                    }
                    (v.owner, v.start as usize + i)
                }
                _ => (args[0], i),
            };
            match owner(frame, r, field) {
                Buffer::Array(v) => *v.get_mut(i).ok_or("index out of bounds")? = integer(&value),
                Buffer::Packed(p) => {
                    let width = p.element.element_width().unwrap();
                    if i >= p.bytes.len() / width {
                        return Err("index out of bounds".into());
                    }
                    store(&mut p.bytes[i * width..(i + 1) * width], &value);
                }
                Buffer::Text(_) => unreachable!("verified array"),
            }
            return Ok(Nil);
        }
        Push => {
            match arg(1).clone() {
                Int(n) => {
                    charge(limits, 8)?;
                    let Buffer::Array(v) = owner(frame, args[0], field) else {
                        unreachable!()
                    };
                    v.push(n);
                }
                Str(s) => {
                    charge(limits, s.len())?;
                    let Buffer::Text(v) = owner(frame, args[0], field) else {
                        unreachable!()
                    };
                    v.push_str(&s);
                }
                value => {
                    let Buffer::Packed(p) = owner(frame, args[0], field) else {
                        unreachable!()
                    };
                    let width = p.element.element_width().unwrap();
                    charge(limits, width)?;
                    let start = p.bytes.len();
                    p.bytes.resize(start + width, 0);
                    store(&mut p.bytes[start..], &value);
                }
            }
            return Ok(Nil);
        }
        _ => unreachable!(),
    };
    Ok(Owned(Box::new(data)))
}
