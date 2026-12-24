//! TBC 1.0 through 1.13. Every wire tag and width is explicit. Never transmute Rust layouts.
use crate::number::Number;
use std::{io::Read, path::Path, rc::Rc};

pub type Id = u16;
pub const NONE: Id = Id::MAX;
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_FUNCTIONS: usize = 4097;
const MAX_BLOCKS: usize = 8192;
const MAX_OPS: usize = 1_000_000;
const MAGIC: &[u8; 4] = b"TBC\0";
pub const VERSION: u16 = 1;
pub const MAX_MINOR: u16 = 13;

macro_rules! tags {
    ($name:ident { $($variant:ident = $tag:literal),+ $(,)? $(; $($data:ident($id:ty)=$code:literal),+)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name { $($variant=$tag,)+ $($($data($id)=$code,)+)? }
        impl $name {
            pub fn tag(self) -> u8 {
                match self { $(Self::$variant => $tag,)+ $($(Self::$data(_) => $code,)+)? }
            }
        }
        impl TryFrom<u8> for $name {
            type Error=String;
            fn try_from(value:u8)->Result<Self,String>{
                match value { $($tag=>Ok(Self::$variant),)+ _=>Err(format!("unknown {} tag {value}",stringify!($name))) }
            }
        }
    };
}

// Every array family has three distinct wire tags. Keep the mapping in
// one place so the compiler, verifier and VM agree even for empty arrays.
macro_rules! array_kinds {
    ($($element:ident => $owner:ident=$a:literal, $shared:ident=$s:literal, $unique:ident=$m:literal;)+) => {
        tags!(Kind {
            Nil=0, Int=1, Float=2, Bool=3, Str=4, Json=67, Text=6, TextSlice=8,
            I8=10,I16=11,I32=12,I128=13,U8=14,U16=15,U32=16,U64=17,U128=18,F32=19,Char=20,
            $($owner=$a, $shared=$s, $unique=$m,)+ ; Record(Id)=60, Resource(Id)=61, Object(Id)=62, Weak(Id)=63, Sum(Id)=64, OwnedSum(Id)=65, Task(Id)=66
        });
        impl Kind {
            pub fn array(self) -> Option<Self> {
                match self { $(Self::$element => Some(Self::$owner),)+ _ => None }
            }
            pub fn element(self) -> Option<Self> {
                match self {
                    $(Self::$owner | Self::$shared | Self::$unique => Some(Self::$element),)+
                    _ => None
                }
            }
            pub fn borrow(self, mutable: bool) -> Option<Self> {
                match self {
                    $(Self::$owner => Some(if mutable { Self::$unique } else { Self::$shared }),)+
                    Self::Text if !mutable => Some(Self::TextSlice),
                    _ => None
                }
            }
            pub fn owned(self) -> bool {
                matches!(self, Self::Text | Self::Task(_) | Self::OwnedSum(_) | Self::Resource(_) $(| Self::$owner)+)
            }
            pub fn view(self) -> bool {
                matches!(self, Self::TextSlice $(| Self::$shared | Self::$unique)+)
            }
            pub fn writable_array(self) -> bool {
                matches!(self, $(Self::$owner | Self::$unique)|+)
            }
        }
    }
}

array_kinds! {
    Int => Array=5, Slice=7, MutSlice=9;
    I8 => ArrayI8=21, SliceI8=22, MutSliceI8=23;
    I16 => ArrayI16=24, SliceI16=25, MutSliceI16=26;
    I32 => ArrayI32=27, SliceI32=28, MutSliceI32=29;
    I128 => ArrayI128=30, SliceI128=31, MutSliceI128=32;
    U8 => ArrayU8=33, SliceU8=34, MutSliceU8=35;
    U16 => ArrayU16=36, SliceU16=37, MutSliceU16=38;
    U32 => ArrayU32=39, SliceU32=40, MutSliceU32=41;
    U64 => ArrayU64=42, SliceU64=43, MutSliceU64=44;
    U128 => ArrayU128=45, SliceU128=46, MutSliceU128=47;
    F32 => ArrayF32=48, SliceF32=49, MutSliceF32=50;
    Float => ArrayF64=51, SliceF64=52, MutSliceF64=53;
    Bool => ArrayBool=54, SliceBool=55, MutSliceBool=56;
    Char => ArrayChar=57, SliceChar=58, MutSliceChar=59;
}
impl Kind {
    // A task carries a compact description of its result. No recursive
    // types or extra tables are needed for scalars, buffers or checked errors.
    pub fn task(self) -> Option<Self> {
        let result = match self {
            Self::Sum(id) if id < 0x4000 => 0x8000 | id,
            Self::OwnedSum(id) if id < 0x4000 => 0xc000 | id,
            k if (k.tag() < 60 || k == Self::Json) && !k.view() => k.tag() as Id,
            _ => return None,
        };
        Some(Self::Task(result))
    }
    pub fn task_result(self) -> Option<Self> {
        let Self::Task(id) = self else { return None };
        match id {
            0x8000..=0xbfff => Some(Self::Sum(id & 0x3fff)),
            0xc000..=0xffff => Some(Self::OwnedSum(id & 0x3fff)),
            0..=59 | 67 => Self::try_from(id as u8).ok().filter(|k| !k.view()),
            _ => None,
        }
    }
    pub fn sum(self) -> Option<Id> {
        match self {
            Self::Sum(id) | Self::OwnedSum(id) => Some(id),
            _ => None,
        }
    }
    pub fn shape(self) -> Option<Id> {
        match self {
            Self::Record(id) | Self::Resource(id) | Self::Object(id) | Self::Weak(id) => Some(id),
            _ => None,
        }
    }
    pub fn element_width(self) -> Option<usize> {
        match self {
            Self::Char => Some(4),
            Self::Bool => Some(1),
            _ => self.width(),
        }
    }
    pub fn scalar(self) -> bool {
        !self.owned() && !self.view()
    }
}
tags!(Code {
    Const=0, Move=1, ToFloat=2, NegI=3, NegF=4, Not=5,
    AddI=10, SubI=11, MulI=12, DivI=13, RemI=14,
    AddF=20, SubF=21, MulF=22, DivF=23, RemF=24,
    Concat=25, Eq=30, Ne=31, LtI=32, LeI=33, GtI=34, GeI=35,
    LtF=36, LeF=37, GtF=38, GeF=39, Call=40, Show=41,
    Take=42, Drop=43, NewArray=44, NewText=45, CopyBuffer=46, Len=47,
    Get=48, Set=49, Push=50, Borrow=51, BorrowMut=52,
    Cast=53, NegN=54, AddN=55, SubN=56, MulN=57, DivN=58, RemN=59,
    LtN=60, LeN=61, GtN=62, GeN=63,
    Construct=64, Field=65, Update=66, Invoke=67, Downgrade=68, Alive=69, Upgrade=70, Dispatch=71, Pack=72, IsCase=73, Unpack=74, Native=75, Service=76, Range=77, ArraySum=78, Contains=79, Reverse=80, Sort=81, Spawn=82, Await=83, Yield=84, Sleep=85, SumRange=86,
});

#[derive(Debug, Clone, PartialEq)]
pub enum Buffer {
    Array(Vec<i64>),
    Packed(Packed),
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    pub(crate) element: Kind,
    pub(crate) bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub(crate) owner: Id,
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) kind: Kind,
}

// The VM is single-threaded and never lends a field across a call.
// Cell keeps a field exactly one Value wide, without a borrow flag.
#[derive(Clone)]
pub struct ObjectFields(pub(crate) Rc<[std::cell::Cell<Value>]>);

impl PartialEq for ObjectFields {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl std::fmt::Debug for ObjectFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ObjectFields").field(&self.0.len()).finish()
    }
}

#[derive(Debug, Clone)]
pub struct WeakObject(pub(crate) std::rc::Weak<[std::cell::Cell<Value>]>);

impl PartialEq for WeakObject {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaseKey {
    pub(crate) kind: Kind,
    pub(crate) index: Id,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    // The discriminants fit beside the payload in the existing slot.
    Case(CaseKey),
    CaseInt(CaseKey, i64),
    CaseFloat(CaseKey, f64),
    CaseFixed(CaseKey, [u8; 16]),
    CaseBool(CaseKey, bool),
    CaseChar(CaseKey, char),
    CaseStr(CaseKey, Rc<str>),
    CaseBuffer(CaseKey, Box<Buffer>),
    CaseRef(CaseKey, Rc<Value>),
    Nil,
    Int(i64),
    Fixed(Number),
    Float(f64),
    Bool(bool),
    Char(char),
    Str(Rc<str>),
    Json(Rc<serde_json::Value>),
    Task(Id, Rc<std::cell::RefCell<Option<Value>>>),
    Owned(Box<Buffer>),
    Record(Kind, Rc<[Value]>),
    Object(Id, ObjectFields),
    Weak(Id, WeakObject),
    Slice(View),
}
impl Value {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Case(k)
            | Self::CaseInt(k, ..)
            | Self::CaseFloat(k, ..)
            | Self::CaseBool(k, ..)
            | Self::CaseFixed(k, ..)
            | Self::CaseChar(k, ..)
            | Self::CaseStr(k, ..)
            | Self::CaseBuffer(k, ..)
            | Self::CaseRef(k, ..) => k.kind,
            Self::Task(id, _) => Kind::Task(*id),
            Self::Record(k, _) => *k,
            Self::Object(id, _) => Kind::Object(*id),
            Self::Weak(id, _) => Kind::Weak(*id),
            Self::Nil => Kind::Nil,
            Self::Int(_) => Kind::Int,
            Self::Fixed(n) => n.kind(),
            Self::Float(_) => Kind::Float,
            Self::Char(_) => Kind::Char,
            Self::Bool(_) => Kind::Bool,
            Self::Str(_) => Kind::Str,
            Self::Json(_) => Kind::Json,
            Self::Slice(v) => v.kind,
            Self::Owned(buffer) => match **buffer {
                Buffer::Array(_) => Kind::Array,
                Buffer::Packed(ref p) => p.element.array().expect("array element"),
                Buffer::Text(_) => Kind::Text,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Op {
    pub code: Code,
    pub a: Id,
    pub b: Id,
    pub c: Id,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub target: Id,
    pub value: Id,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Return(Id),
    Jump(Edge),
    Branch(Id, Edge, Edge),
}

#[derive(Debug, PartialEq)]
pub struct Block {
    pub param: Id,
    pub ops: Vec<Op>,
    pub end: End,
}

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub arity: Id,
    pub result: Kind,
    pub slots: Vec<Kind>,
    pub lists: Vec<Vec<Id>>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Hierarchy {
    // Sorted transitive closure. Parents always precede their children.
    pub supers: Vec<Id>,
    pub abstract_type: bool,
}

#[derive(Debug, PartialEq)]
pub struct DispatchTable {
    // First parameter is the static receiver. Sorted (concrete type, function)
    // pairs keep the table proportional to the number of implementations.
    pub params: Vec<Kind>,
    pub result: Kind,
    pub targets: Vec<(Id, Id)>,
}

#[derive(Debug, PartialEq, Default)]
pub struct Module {
    pub sums: Vec<Vec<Kind>>,
    pub dispatch: Vec<DispatchTable>,
    pub hierarchy: Vec<Hierarchy>,
    pub shapes: Vec<Vec<Kind>>,
    pub constants: Vec<Value>,
    pub functions: Vec<Function>,
}

impl Module {
    pub fn subtype(&self, child: Id, parent: Id) -> bool {
        child == parent
            || self
                .hierarchy
                .get(child as usize)
                .is_some_and(|h| h.supers.binary_search(&parent).is_ok())
    }
    pub fn minor(&self) -> u16 {
        if self
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.ops)
            .any(|op| op.code == Code::SumRange)
        {
            return 13;
        }
        let new_kind = |k: &Kind| {
            matches!(k, Kind::Json | Kind::Task(67))
                || k.task_result()
                    .and_then(Kind::sum)
                    .and_then(|id| self.sums.get(id as usize))
                    .is_some_and(|cases| cases.iter().any(|c| matches!(c, Kind::Record(_))))
        };
        if self
            .shapes
            .iter()
            .flatten()
            .chain(self.sums.iter().flatten())
            .any(new_kind)
            || self.functions.iter().any(|f| {
                f.slots.iter().chain([&f.result]).any(new_kind)
                    || f.blocks
                        .iter()
                        .flat_map(|b| &b.ops)
                        .any(|op| op.code == Code::Service && op.b >= 50)
            })
        {
            return 12;
        }
        if self.functions.iter().any(|f| {
            f.slots
                .iter()
                .chain([&f.result])
                .any(|k| matches!(k, Kind::Task(_)))
                || f.blocks
                    .iter()
                    .flat_map(|b| &b.ops)
                    .any(|op| op.code.tag() >= Code::Spawn.tag())
        }) {
            return 11;
        }
        if self
            .shapes
            .iter()
            .flatten()
            .any(|k| matches!(k, Kind::Object(_)))
        {
            return 10;
        }
        if self
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.ops)
            .any(|op| op.code.tag() >= Code::Service.tag())
        {
            return 9;
        }
        if self
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.ops)
            .any(|o| o.code == Code::Native)
        {
            return 8;
        }
        if !self.sums.is_empty()
            || self.functions.iter().any(|f| {
                f.slots.iter().chain([&f.result]).any(|k| k.sum().is_some())
                    || f.blocks
                        .iter()
                        .flat_map(|b| &b.ops)
                        .any(|op| op.code.tag() >= Code::Pack.tag())
            })
        {
            return 7;
        }
        if !self.hierarchy.is_empty()
            || !self.dispatch.is_empty()
            || self
                .functions
                .iter()
                .flat_map(|f| &f.blocks)
                .flat_map(|b| &b.ops)
                .any(|o| o.code == Code::Dispatch)
        {
            return 6;
        }
        if self
            .shapes
            .iter()
            .flatten()
            .any(|k| matches!(k, Kind::Weak(_)))
            || self.functions.iter().any(|f| {
                f.slots
                    .iter()
                    .chain([&f.result])
                    .any(|k| matches!(k, Kind::Object(_) | Kind::Weak(_)))
                    || f.blocks
                        .iter()
                        .flat_map(|b| &b.ops)
                        .any(|op| op.code.tag() >= Code::Downgrade.tag())
            })
        {
            return 5;
        }
        if !self.shapes.is_empty()
            || self.functions.iter().any(|f| {
                f.result.shape().is_some()
                    || f.slots.iter().any(|k| k.shape().is_some())
                    || f.blocks
                        .iter()
                        .flat_map(|b| &b.ops)
                        .any(|op| op.code.tag() >= Code::Construct.tag())
            })
        {
            return 4;
        }
        if self.functions.iter().any(|f| {
            std::iter::once(&f.result)
                .chain(&f.slots)
                .any(|&k| k.tag() > Kind::Char.tag())
        }) {
            return 3;
        }
        let new_kind = |k: Kind| k.extended() || k == Kind::Char;
        if self.constants.iter().any(|v| new_kind(v.kind()))
            || self.functions.iter().any(|f| {
                new_kind(f.result)
                    || f.slots.iter().any(|k| new_kind(*k))
                    || f.blocks
                        .iter()
                        .flat_map(|b| &b.ops)
                        .any(|op| op.code as u8 >= Code::Cast as u8)
            })
        {
            return 2;
        }
        u16::from(self.functions.iter().any(|f| {
            !f.result.scalar()
                || f.slots.iter().any(|k| !k.scalar())
                || f.blocks
                    .iter()
                    .flat_map(|b| &b.ops)
                    .any(|op| op.code as u8 >= Code::Take as u8)
        }))
    }
}

fn short(n: usize) -> Result<Id, String> {
    Id::try_from(n).map_err(|_| "too many bytecode items".into())
}

struct Writer(Vec<u8>);
impl Writer {
    fn byte(&mut self, v: u8) {
        self.0.push(v);
    }
    fn id(&mut self, v: Id) {
        self.0.extend(v.to_le_bytes());
    }
    fn kind(&mut self, k: Kind) {
        self.byte(k.tag());
        if let Kind::Task(id) = k {
            self.id(id)
        } else if let Some(id) = k.shape().or_else(|| k.sum()) {
            self.id(id);
        }
    }
    fn count(&mut self, n: usize) -> Result<(), String> {
        self.id(short(n)?);
        Ok(())
    }
    fn word(&mut self, n: usize) -> Result<(), String> {
        if n > MAX_BYTES || self.0.len() > MAX_BYTES {
            return Err("bytecode size limit exceeded".into());
        }
        self.0.extend((n as u32).to_le_bytes());
        Ok(())
    }
    fn string(&mut self, s: &str) -> Result<(), String> {
        self.word(s.len())?;
        self.0.extend(s.as_bytes());
        Ok(())
    }
    fn edge(&mut self, e: Edge) {
        self.id(e.target);
        self.id(e.value);
    }
}

pub fn encode(module: &Module) -> Result<Vec<u8>, String> {
    let mut w = Writer(MAGIC.to_vec());
    w.id(VERSION);
    w.id(module.minor());
    w.id(0);
    w.id(0); // major, minor, flags, entry
    w.word(0)?;
    w.word(0)?; // section lengths filled after emission
    let start = w.0.len();
    w.count(module.constants.len())?;
    for value in &module.constants {
        w.byte(value.kind().tag());
        match value {
            Value::Nil => {}
            Value::Fixed(n) if n.kind().extended() => w.0.extend(n.bytes()),
            Value::Int(i) => w.0.extend(i.to_le_bytes()),
            Value::Float(f) => w.0.extend(f.to_le_bytes()),
            Value::Char(ch) => w.0.extend((*ch as u32).to_le_bytes()),
            Value::Bool(b) => w.byte(u8::from(*b)),
            Value::Str(s) => w.string(s)?,
            _ => return Err("non-scalar constant".into()),
        }
    }
    let mid = w.0.len();
    if module.functions.is_empty() || module.functions.len() > MAX_FUNCTIONS {
        return Err("invalid function count".into());
    }
    if module.minor() >= 4 {
        w.count(module.shapes.len())?;
        for fields in &module.shapes {
            w.count(fields.len())?;
            for &k in fields {
                w.kind(k);
            }
        }
    }
    if module.minor() >= 6 {
        if module.hierarchy.len() != module.shapes.len() {
            return Err("missing class metadata".into());
        }
        for h in &module.hierarchy {
            w.byte(u8::from(h.abstract_type));
            w.count(h.supers.len())?;
            for &id in &h.supers {
                w.id(id);
            }
        }
        w.count(module.dispatch.len())?;
        for table in &module.dispatch {
            w.count(table.params.len())?;
            for &p in &table.params {
                w.kind(p);
            }
            w.kind(table.result);
            w.count(table.targets.len())?;
            for &(class, function) in &table.targets {
                w.id(class);
                w.id(function);
            }
        }
    }
    if module.minor() >= 7 {
        w.count(module.sums.len())?;
        for variants in &module.sums {
            w.count(variants.len())?;
            for &k in variants {
                w.kind(k);
            }
        }
    }
    w.count(module.functions.len())?;
    let mut remaining = MAX_OPS;
    for f in &module.functions {
        w.string(&f.name)?;
        w.id(f.arity);
        w.kind(f.result);
        w.count(f.slots.len())?;
        for &k in &f.slots {
            w.kind(k);
        }
        remaining = remaining
            .checked_sub(f.lists.len())
            .ok_or("instruction limit exceeded")?;
        w.count(f.lists.len())?;
        for args in &f.lists {
            w.count(args.len())?;
            for &a in args {
                w.id(a);
            }
            if w.0.len() > MAX_BYTES {
                return Err("bytecode size limit exceeded".into());
            }
        }
        if f.blocks.is_empty() || f.blocks.len() > MAX_BLOCKS {
            return Err("invalid block count".into());
        }
        w.count(f.blocks.len())?;
        for block in &f.blocks {
            w.id(block.param);
            remaining = remaining
                .checked_sub(block.ops.len() + 1)
                .ok_or("instruction limit exceeded")?;
            w.word(block.ops.len())?;
            for op in &block.ops {
                w.byte(op.code as u8);
                w.id(op.a);
                w.id(op.b);
                w.id(op.c);
            }
            match block.end {
                End::Return(r) => {
                    w.byte(0);
                    w.id(r);
                }
                End::Jump(e) => {
                    w.byte(1);
                    w.edge(e);
                }
                End::Branch(r, y, n) => {
                    w.byte(2);
                    w.id(r);
                    w.edge(y);
                    w.edge(n);
                }
            }
        }
    }
    let end = w.0.len();
    if end > MAX_BYTES {
        return Err("bytecode size limit exceeded".into());
    }
    w.0[12..16].copy_from_slice(&((mid - start) as u32).to_le_bytes());
    w.0[16..20].copy_from_slice(&((end - mid) as u32).to_le_bytes());
    Ok(w.0)
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (data, rest) = self.0.split_at_checked(n).ok_or("truncated bytecode")?;
        self.0 = rest;
        Ok(data)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn id(&mut self) -> Result<Id, String> {
        Ok(Id::from_le_bytes(self.array()?))
    }
    fn word(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.array()?) as usize)
    }
    fn string(&mut self) -> Result<&'a str, String> {
        let n = self.word()?;
        std::str::from_utf8(self.take(n)?).map_err(|_| "invalid UTF-8".into())
    }
    fn edge(&mut self) -> Result<Edge, String> {
        Ok(Edge {
            target: self.id()?,
            value: self.id()?,
        })
    }
    fn done(self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("trailing bytes".into())
        }
    }
    fn constant(&mut self) -> Result<Value, String> {
        Ok(match Kind::try_from(self.byte()?)? {
            Kind::Nil => Value::Nil,
            k if k.extended() => Value::Fixed(Number::decode(k, self.take(k.width().unwrap())?)?),
            Kind::Int => Value::Int(i64::from_le_bytes(self.array()?)),
            Kind::Float => {
                let f = f64::from_le_bytes(self.array()?);
                if !f.is_finite() {
                    return Err("non-finite constant".into());
                }
                Value::Float(f)
            }
            Kind::Char => Value::Char(
                char::from_u32(u32::from_le_bytes(self.array()?))
                    .ok_or("invalid Unicode scalar")?,
            ),
            Kind::Bool => Value::Bool(match self.byte()? {
                0 => false,
                1 => true,
                _ => return Err("invalid bool".into()),
            }),
            Kind::Str => Value::Str(self.string()?.into()),
            _ => return Err("non-scalar constant".into()),
        })
    }
    fn kind(&mut self) -> Result<Kind, String> {
        match self.byte()? {
            60 => Ok(Kind::Record(self.id()?)),
            61 => Ok(Kind::Resource(self.id()?)),
            62 => Ok(Kind::Object(self.id()?)),
            63 => Ok(Kind::Weak(self.id()?)),
            64 => Ok(Kind::Sum(self.id()?)),
            65 => Ok(Kind::OwnedSum(self.id()?)),
            66 => Ok(Kind::Task(self.id()?)),
            tag => Kind::try_from(tag),
        }
    }
    fn kinds(&mut self) -> Result<Vec<Kind>, String> {
        let count = self.id()?;
        (0..count).map(|_| self.kind()).collect()
    }
    fn function(&mut self, remaining: &mut usize) -> Result<Function, String> {
        let name = self.string()?.to_owned();
        let arity = self.id()?;
        let result = self.kind()?;
        let slots = self.kinds()?;
        let mut lists = Vec::new();
        let list_count = self.id()? as usize;
        *remaining = remaining
            .checked_sub(list_count)
            .ok_or("instruction limit exceeded")?;
        for _ in 0..list_count {
            let n = self.id()? as usize;
            let bytes = self.take(n * 2)?;
            lists.push(
                bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| Id::from_le_bytes([pair[0], pair[1]]))
                    .collect(),
            );
        }
        let count = self.id()? as usize;
        if !(1..=MAX_BLOCKS).contains(&count) {
            return Err("invalid block count".into());
        }
        let mut blocks = Vec::new();
        for _ in 0..count {
            let param = self.id()?;
            let n = self.word()?;
            if n >= *remaining {
                return Err("instruction limit exceeded".into());
            }
            *remaining -= n + 1;
            if n > self.0.len() / 7 {
                return Err("truncated instructions".into());
            }
            let mut ops = Vec::with_capacity(n);
            for _ in 0..n {
                ops.push(Op {
                    code: Code::try_from(self.byte()?)?,
                    a: self.id()?,
                    b: self.id()?,
                    c: self.id()?,
                });
            }
            let end = match self.byte()? {
                0 => End::Return(self.id()?),
                1 => End::Jump(self.edge()?),
                2 => End::Branch(self.id()?, self.edge()?, self.edge()?),
                _ => return Err("invalid terminator".into()),
            };
            blocks.push(Block { param, ops, end });
        }
        Ok(Function {
            name,
            arity,
            result,
            slots,
            lists,
            blocks,
        })
    }
}

/// Decoding validates framing only. Execution additionally requires verification.
pub fn decode(bytes: &[u8]) -> Result<Module, String> {
    decode_versioned(bytes).map(|(module, _)| module)
}

fn decode_versioned(bytes: &[u8]) -> Result<(Module, u16), String> {
    if bytes.len() > MAX_BYTES {
        return Err("bytecode size limit exceeded".into());
    }
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return Err("bad TBC magic".into());
    }
    let major = r.id()?;
    let minor = r.id()?;
    if major != VERSION || minor > MAX_MINOR {
        return Err("unsupported TBC version".into());
    }
    if r.id()? != 0 || r.id()? != 0 {
        return Err("unsupported flags or entry".into());
    }
    let a = r.word()?;
    let b = r.word()?;
    let mut pool = Reader(r.take(a)?);
    let mut code = Reader(r.take(b)?);
    r.done()?;
    let mut module = Module::default();
    for _ in 0..pool.id()? {
        module.constants.push(pool.constant()?);
    }
    pool.done()?;
    if minor >= 4 {
        for _ in 0..code.id()? {
            module.shapes.push(code.kinds()?);
        }
    }
    if minor >= 6 {
        for _ in &module.shapes {
            let abstract_type = match code.byte()? {
                0 => false,
                1 => true,
                _ => return Err("invalid class flags".into()),
            };
            let n = code.id()?;
            if n > 64 {
                return Err("too many supertypes".into());
            }
            let supers = (0..n).map(|_| code.id()).collect::<Result<_, _>>()?;
            module.hierarchy.push(Hierarchy {
                supers,
                abstract_type,
            });
        }
        for _ in 0..code.id()? {
            let params = code.kinds()?;
            let result = code.kind()?;
            let targets = (0..code.id()?)
                .map(|_| Ok((code.id()?, code.id()?)))
                .collect::<Result<Vec<_>, String>>()?;
            module.dispatch.push(DispatchTable {
                params,
                result,
                targets,
            });
        }
    }
    if minor >= 7 {
        for _ in 0..code.id()? {
            module.sums.push(code.kinds()?);
        }
    }
    let n = code.id()? as usize;
    if !(1..=MAX_FUNCTIONS).contains(&n) {
        return Err("invalid function count".into());
    }
    let mut remaining = MAX_OPS;
    for _ in 0..n {
        module.functions.push(code.function(&mut remaining)?);
    }
    code.done()?;
    let required = module.minor();
    if minor < required {
        return Err(format!("module requires TBC 1.{required}"));
    }
    Ok((module, minor))
}

pub fn read(path: &Path) -> Result<Module, String> {
    read_versioned(path).map(|(module, _)| module)
}

/// Preserve the declared minor for compatibility reports, even if the
/// instructions could be encoded with an earlier version.
pub fn read_versioned(path: &Path) -> Result<(Module, u16), String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    decode_versioned(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Module {
        Module {
            sums: vec![],
            dispatch: vec![],
            hierarchy: vec![],
            shapes: vec![],
            constants: vec![
                Value::Nil,
                Value::Int(i64::MIN),
                Value::Float(3.25),
                Value::Str("π".into()),
                Value::Bool(true),
            ],
            functions: vec![Function {
                name: "entry".into(),
                arity: 0,
                result: Kind::Nil,
                slots: vec![Kind::Int],
                lists: vec![vec![0]],
                blocks: vec![Block {
                    param: NONE,
                    ops: vec![
                        Op {
                            code: Code::Const,
                            a: 0,
                            b: 1,
                            c: 0,
                        },
                        Op {
                            code: Code::Show,
                            a: 0,
                            b: 0,
                            c: 0,
                        },
                    ],
                    end: End::Return(NONE),
                }],
            }],
        }
    }

    #[test]
    fn round_trip_and_reject_all_truncations() {
        let bytes = encode(&sample()).unwrap();
        assert_eq!(&bytes[..12], b"TBC\0\x01\0\0\0\0\0\0\0");
        assert_eq!(decode(&bytes).unwrap(), sample());
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_err());
        }
        let mut extra = bytes;
        extra.push(0);
        assert!(decode(&extra).is_err());
    }

    #[test]
    fn reject_invalid_fields() {
        let bytes = encode(&sample()).unwrap();
        let text = bytes.windows(2).position(|s| s == "π".as_bytes()).unwrap();
        for pos in [
            0,
            4,
            6,
            8,
            10,
            12,
            16,
            22,
            text,
            text + 3,
            bytes.len() - 17,
            bytes.len() - 3,
        ] {
            let mut bad = bytes.clone();
            bad[pos] = 255;
            assert!(decode(&bad).is_err(), "byte {pos}");
        }
        let mut bad = bytes;
        bad[12..16].fill(255);
        assert!(decode(&bad).is_err());
    }
}
