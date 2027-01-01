//! The templates of the extension, which `build.rs` compiles.

#![allow(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::disallowed_types,
    unused,
    reason = "generated code"
)]

include!(concat!(env!("OUT_DIR"), "/templates.rs"));
