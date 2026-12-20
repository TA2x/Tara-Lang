//! Work directly on verified buffers. Packed storage has byte alignment, so
//! group bytes into arrays and decode at the point of comparison or addition.
use super::*;

pub(super) fn operate(
    code: Code,
    frame: &mut [Value],
    args: &[Id],
    field: Id,
    limits: &mut Limits,
) -> Result<Value, String> {
    let source = contents(frame, args[0], field);
    let len = source.len();
    let cost = if code == Code::Sort {
        (len as u64).saturating_mul(len.max(2).ilog2() as u64 + 1)
    } else {
        len as u64
    };
    limits.fuel = limits
        .fuel
        .checked_sub(cost)
        .ok_or("instruction limit exceeded")?;
    match code {
        Code::ArraySum => match source {
            Contents::Array(v) => v
                .iter()
                .try_fold(0i64, |acc, &x| acc.checked_add(x))
                .map(Value::Int)
                .ok_or_else(|| "integer overflow".into()),
            Contents::Packed(kind, bytes) => sum_packed(kind, bytes),
            _ => unreachable!(),
        },
        Code::Contains => {
            let needle = &frame[args[1] as usize];
            Ok(Value::Bool(match source {
                Contents::Array(v) => v.contains(&integer(needle)),
                Contents::Packed(Kind::Float, bytes) => bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|x| f64::from_le_bytes(*x) == float(needle)),
                Contents::Packed(Kind::F32, bytes) => {
                    let n = fixed(needle).real().unwrap() as f32;
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|x| f32::from_le_bytes(*x) == n)
                }
                Contents::Packed(kind, bytes) => {
                    let width = kind.element_width().unwrap();
                    let mut key = [0; 16];
                    store(&mut key[..width], needle);
                    bytes.chunks_exact(width).any(|x| x == &key[..width])
                }
                _ => unreachable!(),
            }))
        }
        Code::Reverse | Code::Sort => {
            let (slot, start) = match &frame[args[0] as usize] {
                Value::Slice(view) => (view.owner, view.start as usize),
                _ => (args[0], 0),
            };
            match owner(frame, slot, field) {
                Buffer::Array(v) => {
                    let slice = &mut v[start..start + len];
                    if code == Code::Sort {
                        slice.sort_unstable()
                    } else {
                        slice.reverse()
                    }
                }
                Buffer::Packed(p) => {
                    let width = p.element.element_width().unwrap();
                    let bytes = &mut p.bytes[start * width..(start + len) * width];
                    reorder(code, p.element, bytes);
                }
                _ => unreachable!(),
            }
            Ok(Value::Nil)
        }
        _ => unreachable!(),
    }
}

fn sum_packed(k: Kind, bytes: &[u8]) -> Result<Value, String> {
    use Kind::*;
    macro_rules! accumulate {
        ($ty:ty) => {{
            let mut total = 0 as $ty;
            for &chunk in bytes.as_chunks::<{ size_of::<$ty>() }>().0 {
                total = total
                    .checked_add(<$ty>::from_le_bytes(chunk))
                    .ok_or("integer overflow")?;
            }
            Value::Fixed(Number::decode(k, &total.to_le_bytes())?)
        }};
    }
    Ok(match k {
        I8 => accumulate!(i8),
        I16 => accumulate!(i16),
        I32 => accumulate!(i32),
        I128 => accumulate!(i128),
        U8 => accumulate!(u8),
        U16 => accumulate!(u16),
        U32 => accumulate!(u32),
        U64 => accumulate!(u64),
        U128 => accumulate!(u128),
        F32 => Value::Fixed(Number::single(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .fold(0.0, |a, x| a + f32::from_le_bytes(*x)),
        )?),
        Float => Value::Float(
            bytes
                .as_chunks::<8>()
                .0
                .iter()
                .fold(0.0, |a, x| a + f64::from_le_bytes(*x)),
        ),
        _ => unreachable!(),
    })
}

fn reorder(code: Code, k: Kind, bytes: &mut [u8]) {
    use Kind::*;
    macro_rules! order {
        ($ty:ty, $cmp:ident) => {{
            let slice = bytes.as_chunks_mut::<{ size_of::<$ty>() }>().0;
            if code == Code::Sort {
                slice.sort_unstable_by(|a, b| {
                    <$ty>::from_le_bytes(*a).$cmp(&<$ty>::from_le_bytes(*b))
                });
            } else {
                slice.reverse()
            }
        }};
    }
    match k {
        I8 => order!(i8, cmp),
        I16 => order!(i16, cmp),
        I32 => order!(i32, cmp),
        I128 => order!(i128, cmp),
        U8 | Bool => order!(u8, cmp),
        U16 => order!(u16, cmp),
        U32 | Char => order!(u32, cmp),
        U64 => order!(u64, cmp),
        U128 => order!(u128, cmp),
        F32 => order!(f32, total_cmp),
        Float => order!(f64, total_cmp),
        _ => unreachable!(),
    }
}
