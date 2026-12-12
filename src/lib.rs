//! Shared implementation for the `rsdocs` and `shell_index` binaries.
//!
//! The crate is split into small modules:
//!
//! * [`shell_index`] – renders the small first-level redirect page.
//! * [`toolchain`] – finds rustup toolchains and their std documentation.
//! * [`staging`] – copies files and atomically publishes the result.
//! * [`zip`] – a small ZIP writer that always sets the UTF-8 name flag.
//! * [`cargo_doc`] – drives `cargo doc` and reads `cargo metadata`.
//! * [`naming`] – package/file-name helpers and version parsing.

pub mod cargo_doc;
pub mod naming;
pub mod shell_index;
pub mod staging;
pub mod toolchain;
pub mod zip;
