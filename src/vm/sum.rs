use super::*;
use std::rc::Rc;

pub(super) fn pack(
    kind: Kind,
    tag: Id,
    value: Value,
    limits: &mut Limits,
) -> Result<Value, String> {
    use Value::*;
    let key = CaseKey { kind, index: tag };
    Ok(match value {
        Nil => Case(key),
        Int(x) => CaseInt(key, x),
        Float(x) => CaseFloat(key, x),
        Fixed(x) => CaseFixed(key, x.bytes),
        Bool(x) => CaseBool(key, x),
        Char(x) => CaseChar(key, x),
        Str(x) => CaseStr(key, x),
        Owned(x) => CaseBuffer(key, x),
        Json(_) | Object(..) | Weak(..) | Record(..) => {
            buffer::charge(
                limits,
                2 * std::mem::size_of::<usize>() + std::mem::size_of::<Value>(),
            )?;
            CaseRef(key, Rc::new(value))
        }
        _ => unreachable!("verified payload"),
    })
}

pub(super) fn tag(value: &Value) -> Id {
    use Value::*;
    match value {
        Case(t)
        | CaseInt(t, _)
        | CaseFloat(t, _)
        | CaseFixed(t, _)
        | CaseBool(t, _)
        | CaseChar(t, _)
        | CaseStr(t, _)
        | CaseBuffer(t, _)
        | CaseRef(t, _) => t.index,
        _ => unreachable!("verified sum"),
    }
}

pub(super) fn unpack(value: Value, kind: Kind) -> Value {
    use Value::*;
    match value {
        CaseInt(_, x) => Int(x),
        CaseFloat(_, x) => Float(x),
        CaseFixed(_, bytes) => Fixed(Number { kind, bytes }),
        CaseBool(_, x) => Bool(x),
        CaseChar(_, x) => Char(x),
        CaseStr(_, x) => Str(x),
        CaseBuffer(_, x) => Owned(x),
        CaseRef(_, x) => Rc::unwrap_or_clone(x),
        _ => unreachable!("verified payload"),
    }
}
