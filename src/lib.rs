//! Source-level Rust lint rules that complement upstream Clippy.

mod naming;
pub mod padding;

pub use naming::NamingViolation;
