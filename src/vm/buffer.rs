//! Buffer access is frame-local. Transfer moves the descriptor, and only
//! CopyBuffer duplicates elements. No references survive a stack resize.
use super::*;

pub(super) fn transfer(value: &mut Value) -> Value {
    if matches!(value, Value::Owned(_)) {
        std::mem::replace(value, Value::Nil)
    } else {
        value.clone()
    }
}

pub(super) enum Contents<'a> {
    Array(&'a [i64]),
    Text(&'a str),
}

impl Contents<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Array(v) => v.len(),
            Self::Text(s) => s.len(),
        }
    }
}

pub(super) fn contents(frame: &[Value], r: Id) -> Contents<'_> {
    if let Value::Slice(v) = &frame[r as usize] {
        let range = v.start as usize..v.end as usize;
        let Value::Owned(buf) = &frame[v.owner as usize] else {
            unreachable!("verified loan")
        };
        return match &**buf {
            Buffer::Array(a) => Contents::Array(&a[range]),
            Buffer::Text(s) => Contents::Text(&s[range]),
        };
    }
    let Value::Owned(buf) = &frame[r as usize] else {
        unreachable!("verified owner")
    };
    match &**buf {
        Buffer::Array(v) => Contents::Array(v),
        Buffer::Text(s) => Contents::Text(s),
    }
}

fn owner(frame: &mut [Value], r: Id) -> &mut Buffer {
    let Value::Owned(buf) = &mut frame[r as usize] else {
        unreachable!("verified owner")
    };
    buf
}

fn charge(limits: &mut Limits, bytes: usize) -> Result<(), String> {
    limits.buffer_bytes = limits
        .buffer_bytes
        .checked_sub(bytes)
        .ok_or("buffer limit exceeded")?;
    Ok(())
}

fn index(v: &Value) -> Result<usize, String> {
    usize::try_from(integer(v)).map_err(|_| "index out of bounds".into())
}

pub(super) fn operate(
    code: Code,
    frame: &mut [Value],
    args: &[Id],
    limits: &mut Limits,
) -> Result<Value, String> {
    use Code::*;
    use Value::*;
    let arg = |i: usize| &frame[args[i] as usize];
    let data = match code {
        NewArray => {
            charge(limits, args.len() * 8)?;
            Buffer::Array(args.iter().map(|&r| integer(&frame[r as usize])).collect())
        }
        NewText => {
            let Str(s) = arg(0) else { unreachable!() };
            charge(limits, s.len())?;
            Buffer::Text(s.to_string())
        }
        Borrow | BorrowMut => {
            let source = contents(frame, args[0]);
            let (start, end) = if args.len() == 1 {
                (0, source.len())
            } else {
                (index(arg(1))?, index(arg(2))?)
            };
            if start > end || end > source.len() {
                return Err("slice out of bounds".into());
            }
            let kind = match source {
                Contents::Text(s) => {
                    if !s.is_char_boundary(start) || !s.is_char_boundary(end) {
                        return Err("invalid UTF-8 boundary".into());
                    }
                    Kind::TextSlice
                }
                Contents::Array(_) if code == BorrowMut => Kind::MutSlice,
                Contents::Array(_) => Kind::Slice,
            };
            return Ok(Slice(View {
                owner: args[0],
                start: start as u32,
                end: u32::try_from(end).map_err(|_| "slice too large")?,
                kind,
            }));
        }
        CopyBuffer => match contents(frame, args[0]) {
            Contents::Array(v) => {
                charge(limits, v.len() * 8)?;
                Buffer::Array(v.to_vec())
            }
            Contents::Text(s) => {
                charge(limits, s.len())?;
                Buffer::Text(s.to_owned())
            }
        },
        Len => return Ok(Int(contents(frame, args[0]).len() as i64)),
        Get => {
            let Contents::Array(v) = contents(frame, args[0]) else {
                unreachable!()
            };
            return Ok(Int(*v.get(index(arg(1))?).ok_or("index out of bounds")?));
        }
        Set => {
            let i = index(arg(1))?;
            let value = integer(arg(2));
            let (r, i) = match arg(0) {
                Slice(v) => {
                    if i >= (v.end - v.start) as usize {
                        return Err("index out of bounds".into());
                    }
                    (v.owner, v.start as usize + i)
                }
                _ => (args[0], i),
            };
            let Buffer::Array(v) = owner(frame, r) else {
                unreachable!()
            };
            *v.get_mut(i).ok_or("index out of bounds")? = value;
            return Ok(Nil);
        }
        Push => {
            match arg(1).clone() {
                Int(n) => {
                    charge(limits, 8)?;
                    let Buffer::Array(v) = owner(frame, args[0]) else {
                        unreachable!()
                    };
                    v.push(n);
                }
                Str(s) => {
                    charge(limits, s.len())?;
                    let Buffer::Text(v) = owner(frame, args[0]) else {
                        unreachable!()
                    };
                    v.push_str(&s);
                }
                _ => unreachable!(),
            }
            return Ok(Nil);
        }
        _ => unreachable!(),
    };
    Ok(Owned(Box::new(data)))
}
