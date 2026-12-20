//! The compiler and TVM share a closed service table. Wire IDs are stable.
//! Ordinary Tara functions in stdlib/ need no service ID.
use crate::format::{End, Function, Id, Kind, Module, Op};
use Kind::*;

pub struct Signature {
    pub module: &'static str,
    pub name: &'static str,
    pub args: &'static [(&'static str, Kind)],
    pub result: Kind,
    pub throws: bool,
}

macro_rules! services {
    ($($variant:ident = $id:literal, $module:ident.$name:ident($($arg:ident:$kind:ident),*) -> $result:ident, $throws:literal;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        pub enum Service { $($variant = $id,)+ }
        impl Service {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];
            pub fn decode(id:Id)->Option<Self> {
                match id { $($id => Some(Self::$variant),)+ _=> None }
            }
            pub fn signature(self)->Signature {
                match self {
                    $(Self::$variant => Signature {
                        module:stringify!($module), name:stringify!($name),
                        args:&[$((stringify!($arg), $kind)),*], result:$result, throws:$throws
                    },)+
                }
            }
        }
    }
}

services! {
    Sqrt = 1, math._sqrt(value:Float) -> Float, true;
    Pow = 2, math._pow(base:Float, exponent:Float) -> Float, true;
    Floor = 3, math.floor(value:Float) -> Float, false;
    Ceil = 4, math.ceil(value:Float) -> Float, false;
    Round = 5, math.round(value:Float) -> Float, false;
    Abs = 6, math.abs(value:Float) -> Float, false;
    Trim = 10, strings.trim(value:Str) -> Str, false;
    Upper = 11, strings.upper(value:Str) -> Str, false;
    Lower = 12, strings.lower(value:Str) -> Str, false;
    ByteCount = 13, strings.byteCount(value:Str) -> Int, false;
    Length = 14, strings.length(value:Str) -> Int, false;
    Contains = 15, strings.contains(value:Str, part:Str) -> Bool, false;
    StartsWith = 16, strings.startsWith(value:Str, prefix:Str) -> Bool, false;
    EndsWith = 17, strings.endsWith(value:Str, suffix:Str) -> Bool, false;
    ParseInt = 18, strings.parseInt(value:Str) -> Int, true;
    FromInt = 19, strings.fromInt(value:Int) -> Str, false;
    Write = 20, console.write(value:Str) -> Nil, false;
    ReadLine = 21, console.readLine() -> Str, true;
    Read = 30, file.read(path:Str) -> Str, true;
    WriteFile = 31, file.write(path:Str, value:Str) -> Nil, true;
    Append = 32, file.append(path:Str, value:Str) -> Nil, true;
    Exists = 33, file.exists(path:Str) -> Bool, false;
    Expect = 40, testing.expect(condition:Bool, message:Str) -> Nil, false;
}

pub(crate) fn validate(m: &Module, f: &Function, op: Op) -> Result<(), String> {
    let spec = Service::decode(op.b)
        .ok_or("unknown standard service")?
        .signature();
    let n = f.arity as usize;
    if op.c != 0
        || op.a != f.arity
        || f.slots.len() != n + 1
        || f.slots[n] != f.result
        || !f.lists.is_empty()
        || f.blocks.len() != 1
        || f.blocks[0].ops.len() != 1
        || f.blocks[0].end != End::Return(op.a)
    {
        return Err("invalid standard service wrapper".into());
    }
    let valid_result = if spec.throws {
        matches!(f.result,Sum(id) if m.sums[id as usize]==[spec.result,Str])
    } else {
        f.result == spec.result
    };
    if !valid_result
        || !spec
            .args
            .iter()
            .map(|(_, k)| *k)
            .eq(f.slots[..n].iter().copied())
    {
        return Err(format!(
            "invalid signature for {}.{}",
            spec.module, spec.name
        ));
    }
    Ok(())
}
