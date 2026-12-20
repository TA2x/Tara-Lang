//! Tara ABI v1. This module also builds standalone in a Rust cdylib.
#![allow(dead_code)]

pub const VERSION: u32 = 1;
pub const MAX_ARGS: usize = 16;
pub const TEXT_CAPACITY: usize = 4096;
pub const OK: i32 = 0;
pub const ERROR: i32 = 1;
pub const TRAP: i32 = 2;

pub mod tag {
    pub const VOID: u8 = 0;
    pub const INT: u8 = 1;
    pub const FLOAT: u8 = 2;
    pub const BOOL: u8 = 3;
    pub const STRING: u8 = 4;
    pub const I8: u8 = 10;
    pub const I16: u8 = 11;
    pub const I32: u8 = 12;
    pub const U8: u8 = 14;
    pub const U16: u8 = 15;
    pub const U32: u8 = 16;
    pub const U64: u8 = 17;
    pub const F32: u8 = 19;
    pub const CHAR: u8 = 20;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bytes {
    pub data: *const u8,
    pub len: usize,
}

impl Bytes {
    pub fn from_slice(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    /// # Safety
    /// TVM must supply a valid slice for the entire borrow. Never retain it.
    pub unsafe fn borrow(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}

#[repr(C)]
pub struct Signature {
    pub version: u32,
    pub package: Bytes,
    pub name: Bytes,
    pub params: Bytes,
    pub result: u8,
    pub throws: u8,
}

impl Signature {
    /// # Safety
    /// Call only inside the resolver on a signature supplied by TVM.
    pub unsafe fn matches(
        &self,
        package: &str,
        name: &str,
        params: &[u8],
        result: u8,
        throws: bool,
    ) -> bool {
        self.version == VERSION
            && self.result == result
            && self.throws == u8::from(throws)
            && unsafe {
                self.package.borrow() == package.as_bytes()
                    && self.name.borrow() == name.as_bytes()
                    && self.params.borrow() == params
            }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Arg {
    pub bits: u64,
    pub text: Bytes,
}

#[repr(C)]
pub struct Output {
    pub bits: u64,
    pub len: usize,
    pub text: [u8; TEXT_CAPACITY],
}

impl Output {
    pub fn write(&mut self, text: &str, status: i32) -> i32 {
        let Some(dest) = self.text.get_mut(..text.len()) else {
            return TRAP;
        };
        dest.copy_from_slice(text.as_bytes());
        self.len = text.len();
        status
    }
}

pub type Call = unsafe extern "C" fn(*const Arg, *mut Output) -> i32;
pub type Resolve = unsafe extern "C" fn(*const Signature) -> Option<Call>;

/// Contain unwinding Rust panics before returning across extern "C".
pub fn guard(body: impl FnOnce() -> i32 + std::panic::UnwindSafe) -> i32 {
    match std::panic::catch_unwind(body) {
        Ok(code) => code,
        Err(payload) => {
            // A custom panic payload's destructor can itself panic.
            std::mem::forget(payload);
            TRAP
        }
    }
}
