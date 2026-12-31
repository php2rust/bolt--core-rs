//! An unofficial port of the Bolt CMS core (`bolt/core` 6.1.10) to Rust, on
//! the ported Symfony, Doctrine and Twig packages.

// The compiled templates name the functions of `twig` as `::bolt::twig`.
extern crate self as bolt;

pub mod address;
pub mod api;
pub mod backend_menu;
mod cache;
pub mod canonical;
pub mod configuration;
pub mod console;
pub mod controller;
pub mod doctrine;
pub mod editing;
pub mod embed;
pub mod encore;
pub mod entity;
pub mod error;
pub mod events;
pub mod excerpt;
pub mod extension;
pub mod files;
mod fixtures;
pub mod form;
pub mod image;
pub mod journal;
pub mod kernel;
pub mod locale;
pub mod mailer;
mod markdown;
pub mod menu;
pub mod notifications;
pub mod presentation;
pub mod repository;
pub mod rich_text;
pub mod routing;
mod sanitiser;
pub mod security;
pub mod serialiser;
pub mod server;
pub mod services;
pub mod site;
pub mod storage;
pub mod support;
pub mod template_chooser;
pub mod templates;
pub mod templating;
mod thumbnail;
pub mod translations;
pub mod twig;
pub mod validation;
pub mod version;
pub mod widget;
