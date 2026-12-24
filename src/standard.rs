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
    Sqrt = 1, Math._sqrt(value:Float) -> Float, true;
    Pow = 2, Math._pow(base:Float, exponent:Float) -> Float, true;
    Floor = 3, Math.Floor(value:Float) -> Float, false;
    Ceil = 4, Math.Ceil(value:Float) -> Float, false;
    Round = 5, Math.Round(value:Float) -> Float, false;
    Abs = 6, Math.Abs(value:Float) -> Float, false;
    Trim = 10, Strings.Trim(value:Str) -> Str, false;
    Upper = 11, Strings.Upper(value:Str) -> Str, false;
    Lower = 12, Strings.Lower(value:Str) -> Str, false;
    ByteCount = 13, Strings.ByteCount(value:Str) -> Int, false;
    Length = 14, Strings.Length(value:Str) -> Int, false;
    Contains = 15, Strings.Contains(value:Str, part:Str) -> Bool, false;
    StartsWith = 16, Strings.StartsWith(value:Str, prefix:Str) -> Bool, false;
    EndsWith = 17, Strings.EndsWith(value:Str, suffix:Str) -> Bool, false;
    ParseInt = 18, Strings.ParseInt(value:Str) -> Int, true;
    FromInt = 19, Strings.FromInt(value:Int) -> Str, false;
    Write = 20, IO.Write(value:Str) -> Nil, false;
    ReadLine = 21, IO.ReadLine() -> Str, true;
    Read = 30, File.Read(path:Str) -> Str, true;
    WriteFile = 31, File.Write(path:Str, value:Str) -> Nil, true;
    Append = 32, File.Append(path:Str, value:Str) -> Nil, true;
    Exists = 33, File.Exists(path:Str) -> Bool, false;
    Parse = 50, JSON.Parse(source:Str) -> Json, true;
    Stringify = 51, JSON.Stringify(value:Json) -> Str, false;
    AsString = 52, JSON.AsString(value:Json) -> Str, true;
    AsInt = 53, JSON.AsInt(value:Json) -> Int, true;
    AsFloat = 54, JSON.AsFloat(value:Json) -> Float, true;
    AsBool = 55, JSON.AsBool(value:Json) -> Bool, true;
    IsNull = 56, JSON.IsNull(value:Json) -> Bool, false;
    At = 57, JSON.At(value:Json,index:Int) -> Json, true;
    Count = 58, JSON.Count(value:Json) -> Int, true;
    FromString = 59, JSON.FromString(value:Str) -> Json, false;
    JsonInt = 60, JSON.FromInt(value:Int) -> Json, false;
    JsonFloat = 61, JSON.FromFloat(value:Float) -> Json, true;
    JsonBool = 62, JSON.FromBool(value:Bool) -> Json, false;
    NewArray = 63, JSON.NewArray() -> Json, false;
    Add = 64, JSON.Add(items:Json,value:Json) -> Json, true;
    New = 65, Dict.New() -> Json, false;
    Get = 66, Dict.Get(data:Json,key:Str) -> Json, true;
    Set = 67, Dict.Set(data:Json,key:Str,value:Json) -> Json, true;
    Has = 68, Dict.Has(data:Json,key:Str) -> Bool, false;
    Remove = 69, Dict.Remove(data:Json,key:Str) -> Json, true;
    Keys = 70, Dict.Keys(data:Json) -> Json, true;
    Null = 71, JSON.Null() -> Json, false;
    TcpListen = 80, TCP.Listen(address:Str) -> Int, true;
    TcpConnect = 81, TCP.Connect(address:Str) -> Int, true;
    TcpAccept = 82, TCP.Accept(listener:Int) -> Int, true;
    TcpAddress = 83, TCP.Address(socket:Int) -> Str, true;
    TcpRead = 84, TCP.ReadLine(socket:Int) -> Str, true;
    TcpWrite = 85, TCP.Write(socket:Int,message:Str) -> Nil, true;
    TcpClose = 86, TCP.Close(socket:Int) -> Nil, true;
    UdpBind = 90, UDP.Bind(address:Str) -> Int, true;
    UdpAddress = 91, UDP.Address(socket:Int) -> Str, true;
    UdpSend = 92, UDP.Send(socket:Int,address:Str,message:Str) -> Nil, true;
    UdpReceive = 93, UDP.Receive(socket:Int) -> Str, true;
    UdpClose = 94, UDP.Close(socket:Int) -> Nil, true;
    UdpFrom = 95, UDP.ReceiveFrom(socket:Int) -> Json, true;
    HttpGet = 100, HTTP._get(url:Str) -> Json, true;
    HttpPost = 101, HTTP._post(url:Str,body:Str,contentType:Str) -> Json, true;
    HttpListen = 102, HTTP.Listen(address:Str) -> Int, true;
    HttpAddress = 103, HTTP.Address(server:Int) -> Str, true;
    HttpAccept = 104, HTTP._accept(server:Int) -> Json, true;
    HttpRespond = 105, HTTP._respond(request:Int,status:Int,body:Str,isJSON:Bool) -> Nil, true;
    HttpClose = 106, HTTP.Close(server:Int) -> Nil, true;
    DbOpen = 110, SQLite.Open(path:Str) -> Int, true;
    DbClose = 111, SQLite.Close(db:Int) -> Nil, true;
    DbExecute = 112, SQLite.ExecuteWith(db:Int,sql:Str,params:Json) -> Int, true;
    DbQuery = 113, SQLite.QueryWith(db:Int,sql:Str,params:Json) -> Json, true;
    Expect = 40, Testing.Expect(condition:Bool, message:Str) -> Nil, false;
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
