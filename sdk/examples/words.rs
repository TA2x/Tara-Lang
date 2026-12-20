//! Compile as a standalone cdylib. No compiler or VM dependency.
#[path = "../../src/native/abi.rs"]
mod abi;
use abi::{tag, Arg, Call, Output, Signature, ERROR, OK, TRAP};

unsafe extern "C" fn byte_count(args: *const Arg, out: *mut Output) -> i32 {
    // SAFETY: the resolver requires one String argument. TVM owns both buffers.
    unsafe { (*out).bits = (*args).text.len as u64 };
    OK
}

unsafe extern "C" fn uppercase(args: *const Arg, out: *mut Output) -> i32 {
    abi::guard(|| {
        // SAFETY: the input is borrowed for this call and output is exclusive.
        let bytes = unsafe { (*args).text.borrow() };
        let out = unsafe { &mut *out };
        let Ok(input) = std::str::from_utf8(bytes) else {
            return TRAP;
        };
        let mut len = 0;
        for c in input.chars().flat_map(char::to_uppercase) {
            if c.len_utf8() > out.text.len() - len {
                return out.write("Uppercase text exceeds 4096 bytes", ERROR);
            }
            len += c.encode_utf8(&mut out.text[len..]).len();
        }
        out.len = len;
        OK
    })
}

/// # Safety
/// Called by TVM with a live ABI v1 signature and borrowed slices.
#[no_mangle]
pub unsafe extern "C" fn tara_resolve_v1(signature: *const Signature) -> Option<Call> {
    let s = unsafe { &*signature };
    if unsafe { s.matches("words", "byteCount", &[tag::STRING], tag::INT, false) } {
        Some(byte_count)
    } else if unsafe { s.matches("words", "uppercase", &[tag::STRING], tag::STRING, true) } {
        Some(uppercase)
    } else {
        None
    }
}
