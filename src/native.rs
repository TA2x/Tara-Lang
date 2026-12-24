//! The only native link target is the ABI v1 resolver in a user-approved library.
//! Names embedded in bytecode are identifiers, never paths or dynamic symbols.
pub mod abi;
mod package;
pub mod project;

use crate::{format::*, number::Number, Limits};
use abi::{Arg, Bytes, Output, Signature};
use std::{collections::HashMap, path::PathBuf};

pub fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub fn scalar(k: Kind) -> bool {
    matches!(k, Kind::Bool | Kind::Char | Kind::Str) || k.width().is_some_and(|w| w <= 8)
}

pub(crate) fn name(m: &Module, id: Id) -> Result<&str, String> {
    match m.constants.get(id as usize) {
        Some(Value::Str(s)) if identifier(s) => Ok(s),
        _ => Err("invalid native identifier".into()),
    }
}

fn result(m: &Module, f: &Function) -> Result<Kind, String> {
    match f.result {
        Kind::Sum(id) => match m.sums[id as usize].as_slice() {
            [ok, Kind::Str] => Ok(*ok),
            _ => Err("expected native Result with String error".into()),
        },
        other => Ok(other),
    }
}

pub(crate) fn validate(m: &Module, f: &Function, op: Op) -> Result<(), String> {
    let n = f.arity as usize;
    if n > abi::MAX_ARGS
        || f.slots.len() != n + 1
        || op.a != f.arity
        || f.slots[n] != f.result
        || !f.lists.is_empty()
        || f.blocks.len() != 1
        || f.blocks[0].ops.len() != 1
        || f.blocks[0].end != End::Return(op.a)
    {
        return Err("invalid native wrapper".into());
    }
    name(m, op.b)?;
    name(m, op.c)?;
    let output = result(m, f)?;
    if !f.slots[..n].iter().copied().all(scalar) || !(scalar(output) || output == Kind::Nil) {
        return Err("unsupported native signature".into());
    }
    Ok(())
}

struct Binding {
    call: abi::Call,
    output: Kind,
}

#[derive(Default)]
pub(crate) struct Bindings {
    calls: Vec<Option<Binding>>,
    // Keep code mapped until all calls have returned, even on a VM error.
    libraries: HashMap<String, package::Loaded>,
    scratch: Option<Box<Output>>,
}

impl Bindings {
    pub fn load(m: &Module, grants: &[PathBuf]) -> Result<Self, String> {
        let mut approved = HashMap::new();
        for path in grants {
            let (package, artifact) = package::read(path)?;
            if approved.insert(package.clone(), artifact).is_some() {
                return Err(format!("duplicate trust grant for '{package}'"));
            }
        }
        Self::link(m, approved)
    }

    fn link(m: &Module, mut approved: HashMap<String, package::Artifact>) -> Result<Self, String> {
        let mut bindings = Self::default();
        // First stage and hash every required library. Constructors can run
        // at load time, so none may load until the entire set is approved.
        let mut staged = HashMap::new();
        let mut imports = Vec::new();
        for (index, f) in m.functions.iter().enumerate() {
            let Some(op) = f.blocks[0].ops.first().filter(|op| op.code == Code::Native) else {
                continue;
            };
            let package = name(m, op.b)?;
            if !staged.contains_key(package) {
                let artifact = approved.remove(package).ok_or_else(|| {
                    format!("native package '{package}' requires explicit trust. Review its code and manifest before using --trust <manifest>")
                })?;
                staged.insert(package, artifact.stage()?);
            }
            imports.push((index, package, name(m, op.c)?));
        }
        if let Some(package) = approved.keys().next() {
            return Err(format!("unused trust grant for '{package}'"));
        }
        if imports.is_empty() {
            return Ok(bindings);
        }
        for (package, file) in staged {
            bindings.libraries.insert(package.to_owned(), file.load()?);
        }
        bindings.calls.resize_with(m.functions.len(), || None);
        bindings.scratch = Some(Box::new(Output {
            bits: 0,
            len: 0,
            text: [0; abi::TEXT_CAPACITY],
        }));
        for (index, package, name) in imports {
            let f = &m.functions[index];
            let params = &f.slots[..f.arity as usize];
            let mut tags = [0; abi::MAX_ARGS];
            for (tag, kind) in tags.iter_mut().zip(params) {
                *tag = kind.tag();
            }
            let output = result(m, f)?;
            let sig = Signature {
                version: abi::VERSION,
                package: Bytes::from_slice(package.as_bytes()),
                name: Bytes::from_slice(name.as_bytes()),
                params: Bytes::from_slice(&tags[..params.len()]),
                result: output.tag(),
                throws: f.result.sum().is_some() as u8,
            };
            // SAFETY: all slices live through resolution. Trusted adapters
            // must check every field and return a matching ABI v1 function.
            let call = unsafe { (bindings.libraries[package].resolve)(&sig) }.ok_or_else(|| {
                format!("native signature mismatch or missing export '{package}.{name}'")
            })?;
            bindings.calls[index] = Some(Binding { call, output });
        }
        Ok(bindings)
    }

    pub fn invoke(
        &mut self,
        index: usize,
        f: &Function,
        frame: &[Value],
        limits: &mut Limits,
    ) -> Result<(Id, Value), String> {
        let binding = self.calls[index].as_ref().expect("linked native call");
        let empty = Bytes::from_slice(&[]);
        let mut args = [Arg {
            bits: 0,
            text: empty,
        }; abi::MAX_ARGS];
        for (arg, value) in args.iter_mut().zip(&frame[..f.arity as usize]) {
            match value {
                Value::Str(s) => arg.text = Bytes::from_slice(s.as_bytes()),
                Value::Bool(b) => arg.bits = u64::from(*b),
                Value::Char(c) => arg.bits = *c as u64,
                Value::Int(n) => arg.bits = *n as u64,
                Value::Float(x) => arg.bits = x.to_bits(),
                Value::Fixed(n) => {
                    arg.bits = if n.kind().unsigned() || n.kind() == Kind::F32 {
                        u64::from_le_bytes(n.bytes[..8].try_into().unwrap())
                    } else {
                        n.signed() as u64
                    }
                }
                _ => unreachable!("verified native parameter"),
            }
        }
        let out = self.scratch.as_deref_mut().unwrap();
        out.bits = 0;
        out.len = 0;
        // SAFETY: the verified frame owns all borrowed strings for this call.
        // The signed-off adapter must obey ABI v1 bounds and retain no pointers.
        let status = unsafe { (binding.call)(args.as_ptr(), out) };
        let (tag, kind) = match status {
            abi::OK => (0, binding.output),
            abi::ERROR if f.result.sum().is_some() => (1, Kind::Str),
            abi::ERROR => return Err("native error from a function without throws".into()),
            _ => return Err(format!("native adapter failed with status {status}")),
        };
        Ok((tag, decode(out, kind, limits)?))
    }
}

fn decode(out: &Output, kind: Kind, limits: &mut Limits) -> Result<Value, String> {
    use Kind::*;
    let bits = out.bits;
    if kind != Str && out.len != 0 {
        return Err("unexpected native text".into());
    }
    Ok(match kind {
        Nil if bits == 0 => Value::Nil,
        Bool if bits <= 1 => Value::Bool(bits == 1),
        Char => Value::Char(
            u32::try_from(bits)
                .ok()
                .and_then(char::from_u32)
                .ok_or("invalid native char")?,
        ),
        Int => Value::Int(bits as i64),
        Float if f64::from_bits(bits).is_finite() => Value::Float(f64::from_bits(bits)),
        F32 if bits <= u32::MAX as u64 => {
            Value::Fixed(Number::single(f32::from_bits(bits as u32))?)
        }
        Str => {
            let bytes = out
                .text
                .get(..out.len)
                .ok_or("native output exceeds capacity")?;
            let text = std::str::from_utf8(bytes).map_err(|_| "invalid native UTF-8")?;
            limits.string_bytes = limits
                .string_bytes
                .checked_sub(text.len())
                .ok_or("string limit exceeded")?;
            Value::Str(text.into())
        }
        Nil | Bool | Float | F32 => return Err("invalid native scalar".into()),
        _ if kind.unsigned() => Value::Fixed(Number::integer(kind, false, bits as u128)?),
        _ => Value::Fixed(Number::integer(
            kind,
            (bits as i64) < 0,
            (bits as i64).unsigned_abs() as u128,
        )?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{execute, verify};

    fn wrapper() -> Module {
        let mut entry = Function {
            name: "entry".into(),
            arity: 0,
            result: Kind::Nil,
            slots: vec![],
            lists: vec![],
            blocks: vec![Block {
                param: NONE,
                ops: vec![],
                end: End::Return(NONE),
            }],
        };
        let function = Function {
            name: "echo".into(),
            arity: 1,
            result: Kind::Int,
            slots: vec![Kind::Int, Kind::Int],
            lists: vec![],
            blocks: vec![Block {
                param: NONE,
                ops: vec![Op {
                    code: Code::Native,
                    a: 1,
                    b: 0,
                    c: 1,
                }],
                end: End::Return(1),
            }],
        };
        entry.slots = vec![Kind::Int, Kind::Int];
        entry.lists.push(vec![0]);
        entry.blocks[0].ops = vec![
            Op {
                code: Code::Const,
                a: 0,
                b: 2,
                c: 0,
            },
            Op {
                code: Code::Call,
                a: 1,
                b: 1,
                c: 0,
            },
        ];
        Module {
            functions: vec![entry, function],
            constants: vec![
                Value::Str("demo".into()),
                Value::Str("echo".into()),
                Value::Int(42),
            ],
            ..Module::default()
        }
    }

    #[test]
    fn version_and_trust_are_required() {
        let m = wrapper();
        let mut bytes = crate::format::encode(&m).unwrap();
        assert_eq!(bytes[6], 8);
        assert_eq!(crate::format::decode(&bytes).unwrap(), m);
        bytes[6] = 7;
        assert!(crate::format::decode(&bytes).unwrap_err().contains("1.8"));
        let mut out = vec![];
        let err = execute(&verify(m).unwrap(), Limits::default(), &mut out).unwrap_err();
        assert!(err.contains("explicit trust") && out.is_empty());
    }

    #[test]
    fn rejects_forged_native_instructions() {
        for bad in ["../demo", "", "3test", "hello.so", "a\0b", &"x".repeat(129)] {
            let mut m = wrapper();
            m.constants[0] = Value::Str(bad.into());
            assert!(verify(m).is_err());
        }
        let mutations: &[fn(&mut Function)] = &[
            |f| f.slots[0] = Kind::I128,
            |f| f.blocks[0].ops[0].a = 0,
            |f| f.blocks[0].ops[0].b = 2,
            |f| f.blocks[0].ops[0].c = NONE,
            |f| f.blocks[0].end = End::Return(0),
            |f| {
                let op = f.blocks[0].ops[0];
                f.blocks[0].ops.push(op);
            },
            |f| f.lists.push(vec![]),
        ];
        for mutate in mutations {
            let mut m = wrapper();
            mutate(&mut m.functions[1]);
            assert!(verify(m).is_err());
        }
    }

    #[test]
    fn native_values_are_checked_before_becoming_vm_values() {
        let mut out = Output {
            bits: 0,
            len: 0,
            text: [0; abi::TEXT_CAPACITY],
        };
        let mut limits = Limits {
            string_bytes: 2,
            ..Limits::default()
        };
        for (kind, bits) in [
            (Kind::I8, 128),
            (Kind::U32, 1 << 32),
            (Kind::Bool, 2),
            (Kind::Char, 0xd800),
            (Kind::Float, f64::NAN.to_bits()),
            (Kind::F32, f32::INFINITY.to_bits() as u64),
        ] {
            out.bits = bits;
            assert!(decode(&out, kind, &mut limits).is_err());
        }
        out.len = usize::MAX;
        assert!(decode(&out, Kind::Str, &mut limits).is_err());
        out.len = 1;
        out.text[0] = 255;
        assert!(decode(&out, Kind::Str, &mut limits).is_err());
        out.write("π", abi::OK);
        assert_eq!(
            decode(&out, Kind::Str, &mut limits).unwrap(),
            Value::Str("π".into())
        );
        assert!(decode(&out, Kind::Str, &mut limits).is_err());
    }
}
