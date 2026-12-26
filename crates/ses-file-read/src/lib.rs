//! Pages, words and a small picture out of outside files (ADR 0223).
//!
//! Files come from anywhere, and a broken one can make a reader loop, crash
//! or eat all memory. So the server never reads one itself: [`Apart`] starts
//! `ses-server read-file <type>`, sends it the bytes, and takes the reading
//! back part by part. What came before a crash or the time limit is kept.
//!
//! This keeps SES running. It is not a cage: the process has the rights of
//! the server's own account.

mod apart;
mod office;
mod read;

pub use apart::{Apart, COMMAND, Limits, serve};
pub use read::{InPlace, VERSION, reads};
