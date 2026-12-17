//! Checked numeric operations shared by the compiler, interpreter and TVM.
//! The payload has byte alignment so even a 128-bit literal fits in the
//! existing scalar slot, without a heap allocation or 16-byte alignment.
use crate::format::{Code, Kind};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Number {
    pub(crate) bytes: [u8; 16],
    pub(crate) kind: Kind,
}

impl Kind {
    pub fn width(self) -> Option<usize> {
        use Kind::*;
        Some(match self {
            I8 | U8 => 1,
            I16 | U16 => 2,
            I32 | U32 | F32 => 4,
            Int | U64 | Float => 8,
            I128 | U128 => 16,
            _ => return None,
        })
    }

    pub fn extended(self) -> bool {
        self.width().is_some() && !matches!(self, Self::Int | Self::Float)
    }

    pub fn unsigned(self) -> bool {
        matches!(
            self,
            Self::U8 | Self::U16 | Self::U32 | Self::U64 | Self::U128
        )
    }

    pub fn numeric_name(self) -> &'static str {
        use Kind::*;
        match self {
            I8 => "int8",
            I16 => "int16",
            I32 => "int32",
            Int => "int64",
            I128 => "int128",
            U8 => "uint8",
            U16 => "uint16",
            U32 => "uint32",
            U64 => "uint64",
            U128 => "uint128",
            F32 => "float32",
            Float => "float64",
            _ => unreachable!("numeric kind"),
        }
    }
}

impl Number {
    pub fn kind(self) -> Kind {
        self.kind
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.kind.width().unwrap()]
    }

    pub fn decode(kind: Kind, payload: &[u8]) -> Result<Self, &'static str> {
        if kind.width() != Some(payload.len()) {
            return Err("invalid numeric width");
        }
        let mut bytes = [0; 16];
        bytes[..payload.len()].copy_from_slice(payload);
        let n = Self { kind, bytes };
        if n.real().is_some_and(|v| !v.is_finite()) {
            return Err("non-finite constant");
        }
        Ok(n)
    }

    pub fn from_int(value: i64) -> Self {
        Self::integer(Kind::Int, value.is_negative(), value.unsigned_abs() as u128).unwrap()
    }

    pub fn integer(kind: Kind, negative: bool, magnitude: u128) -> Result<Self, &'static str> {
        let width = kind.width().ok_or("expected an integer type")?;
        if matches!(kind, Kind::F32 | Kind::Float) {
            return Err("expected an integer type");
        }
        let negative = negative && magnitude != 0;
        let max = u128::MAX >> (128 - 8 * width);
        if kind.unsigned() {
            if negative || magnitude > max {
                return Err("integer overflow");
            }
        } else if magnitude > (max >> 1) + u128::from(negative) {
            return Err("integer overflow");
        }
        let bits = if negative {
            magnitude.wrapping_neg()
        } else {
            magnitude
        };
        Self::decode(kind, &bits.to_le_bytes()[..width])
    }

    pub fn float(value: f64) -> Self {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&value.to_le_bytes());
        Self {
            kind: Kind::Float,
            bytes,
        }
    }

    pub fn single(value: f32) -> Result<Self, &'static str> {
        if !value.is_finite() {
            return Err("float32 overflow");
        }
        Self::decode(Kind::F32, &value.to_le_bytes())
    }

    fn f32(self) -> f32 {
        f32::from_le_bytes(self.bytes[..4].try_into().unwrap())
    }
    pub fn real(self) -> Option<f64> {
        match self.kind {
            Kind::F32 => Some(self.f32() as f64),
            Kind::Float => Some(f64::from_le_bytes(self.bytes[..8].try_into().unwrap())),
            _ => None,
        }
    }
    fn unsigned(self) -> u128 {
        u128::from_le_bytes(self.bytes)
    }
    pub fn signed(self) -> i128 {
        let shift = 128 - self.kind.width().unwrap() * 8;
        ((self.unsigned() as i128) << shift) >> shift
    }

    pub fn cast(self, to: Kind) -> Result<Self, &'static str> {
        if self.kind == to {
            return Ok(self);
        }
        if to == Kind::F32 {
            return Self::single(if let Some(v) = self.real() {
                v as f32
            } else if self.kind.unsigned() {
                self.unsigned() as f32
            } else {
                self.signed() as f32
            });
        }
        if to == Kind::Float {
            return Ok(Self::float(if let Some(v) = self.real() {
                v
            } else if self.kind.unsigned() {
                self.unsigned() as f64
            } else {
                self.signed() as f64
            }));
        }
        if let Some(v) = self.real() {
            if !v.is_finite() || v.fract() != 0.0 || v.abs() >= 2f64.powi(128) {
                return Err("expected a finite integer in range");
            }
            Self::integer(to, v < 0.0, v.abs() as u128)
        } else if self.kind.unsigned() {
            Self::integer(to, false, self.unsigned())
        } else {
            let n = self.signed();
            Self::integer(to, n < 0, n.unsigned_abs())
        }
    }

    pub fn negate(self) -> Result<Self, &'static str> {
        if self.kind == Kind::F32 {
            return Self::single(-self.f32());
        }
        if self.kind.unsigned() || !self.kind.extended() {
            return Err("invalid negation");
        }
        let n = self.signed();
        Self::integer(self.kind, n > 0, n.unsigned_abs())
    }

    pub fn compare(self, code: Code, other: Self) -> bool {
        use Code::*;
        let order = if self.kind == Kind::F32 {
            self.f32().partial_cmp(&other.f32()).expect("finite")
        } else if self.kind.unsigned() {
            self.unsigned().cmp(&other.unsigned())
        } else {
            self.signed().cmp(&other.signed())
        };
        match code {
            LtN => order.is_lt(),
            LeN => order.is_le(),
            GtN => order.is_gt(),
            GeN => order.is_ge(),
            _ => unreachable!("numeric comparison"),
        }
    }

    pub fn arithmetic(self, code: Code, other: Self) -> Result<Self, &'static str> {
        use Code::*;
        let k = self.kind;
        if k == Kind::F32 {
            let (x, y) = (self.f32(), other.f32());
            return Self::single(match code {
                AddN => x + y,
                SubN => x - y,
                MulN => x * y,
                DivN if y == 0.0 => return Err("float division by zero"),
                RemN if y == 0.0 => return Err("modulo by zero"),
                DivN => x / y,
                RemN => x % y,
                _ => return Err("invalid numeric operation"),
            });
        }
        macro_rules! checked {
            ($x:expr,$y:expr) => {{
                let (x, y) = ($x, $y);
                match code {
                    AddN => x.checked_add(y),
                    SubN => x.checked_sub(y),
                    MulN => x.checked_mul(y),
                    DivN if y == 0 => return Err("integer division by zero"),
                    RemN if y == 0 => return Err("modulo by zero"),
                    DivN => x.checked_div(y),
                    RemN => x.checked_rem(y),
                    _ => return Err("invalid numeric operation"),
                }
                .ok_or("integer overflow")?
            }};
        }
        if k.unsigned() {
            Self::integer(k, false, checked!(self.unsigned(), other.unsigned()))
        } else {
            let (x, y) = (self.signed(), other.signed());
            if matches!(code, RemN) && y == -1 && x == i128::MIN >> (128 - k.width().unwrap() * 8) {
                return Err("integer overflow");
            }
            let result = checked!(x, y);
            Self::integer(k, result < 0, result.unsigned_abs())
        }
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            Kind::F32 => self.f32().fmt(f),
            Kind::Float => self.real().unwrap().fmt(f),
            k if k.unsigned() => self.unsigned().fmt(f),
            _ => self.signed().fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::Kind::*;

    #[test]
    fn boundary_values_and_checked_operations() {
        for kind in [I8, I16, I32, Int, I128, U8, U16, U32, U64, U128] {
            let width = kind.width().unwrap();
            let max = u128::MAX >> (128 - 8 * width + usize::from(!kind.unsigned()));
            let top = Number::integer(kind, false, max).unwrap();
            assert_eq!(top.to_string(), max.to_string());
            assert_eq!(top.bytes().len(), width);
            assert_eq!(Number::decode(kind, top.bytes()).unwrap(), top);
            if let Some(too_big) = max.checked_add(1) {
                assert!(Number::integer(kind, false, too_big).is_err());
            }
            let one = Number::integer(kind, false, 1).unwrap();
            assert!(top.arithmetic(Code::AddN, one).is_err());
            if kind.unsigned() {
                assert!(Number::integer(kind, true, 1).is_err());
            } else {
                let min = Number::integer(kind, true, max + 1).unwrap();
                assert_eq!(min.to_string(), format!("-{}", max + 1));
                assert!(min.arithmetic(Code::SubN, one).is_err());
                let negative_one = Number::integer(kind, true, 1).unwrap();
                assert!(min.arithmetic(Code::RemN, negative_one).is_err());
                assert!(min.arithmetic(Code::DivN, negative_one).is_err());
            }
        }
    }

    #[test]
    fn checked_conversions() {
        assert!(Number::from_int(-1).cast(U32).is_err());
        assert!(Number::from_int(256).cast(U8).is_err());
        assert!(Number::float(1.5).cast(Int).is_err());
        assert!(Number::float(2f64.powi(128)).cast(U128).is_err());
        assert!(Number::float(f64::MAX).cast(F32).is_err());
        assert!(Number::decode(F32, &f32::NAN.to_le_bytes()).is_err());
        assert_eq!(
            Number::from_int(16_777_217).cast(F32).unwrap().to_string(),
            "16777216"
        );
    }
}
