//! The templates of the theme, which `build.rs` compiles.

#![allow(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::disallowed_types,
    unused,
    reason = "generated code"
)]

include!(concat!(env!("OUT_DIR"), "/theme.rs"));
