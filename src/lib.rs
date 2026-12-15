//! Portable Tara bytecode. This crate has no dependency on the source compiler.
pub mod format;
mod verify;
pub use verify::{verify, Verified};
