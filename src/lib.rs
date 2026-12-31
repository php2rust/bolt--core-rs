//! An unofficial port of the Bolt CMS core (`bolt/core` 6.1.10) to Rust, on
//! the ported Symfony, Doctrine and Twig packages.

// The compiled templates name the functions of `twig` as `::bolt::twig`.
extern crate self as bolt;

pub mod canonical;
pub mod configuration;
pub mod doctrine;
pub mod entity;
pub mod error;
pub mod excerpt;
pub mod locale;
mod markdown;
pub mod menu;
pub mod presentation;
pub mod repository;
pub mod routing;
mod sanitiser;
pub mod services;
pub mod site;
pub mod storage;
pub mod support;
mod thumbnail;
pub mod twig;
pub mod widget;
