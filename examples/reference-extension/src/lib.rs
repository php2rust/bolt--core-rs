//! Port of `acmecorp/reference-extension` 2.0.0, the example that Bolt gives
//! to people who write an extension. Copy this crate to start your own one.
//!
//! A site adds [`extension`] to the list `extensions` in its `main.rs`.

// The compiled templates name this crate.
extern crate self as reference_extension;

use std::sync::Arc;

use bolt::extension::{Code, Extension, Package};

mod controller;
mod declarations;
pub mod functions;
mod listener;
mod templates;
mod widget;

/// `AcmeCorp\ReferenceExtension\Extension`.
pub fn extension() -> Extension {
    Extension {
        package: Some(Package {
            name: "acmecorp/reference-extension".to_owned(),
            description: "📦 This Bolt extension can be used as a starting point to base your own \
                          extensions on."
                .to_owned(),
            authors: vec!["YourNameHere".to_owned()],
            version: "2.0.0".to_owned(),
            source: "https://github.com/bolt/reference-extension.git".to_owned(),
            dependencies: Vec::new(),
        }),
        class: "AcmeCorp\\ReferenceExtension\\Extension".to_owned(),
        name: "AcmeCorp ReferenceExtension".to_owned(),
        default_config: Some(include_str!("../config/config.yaml")),
        widget: Some(|| Arc::new(widget::ReferenceWidget)),
        initialize: Some(listener::register),
        code: Code {
            routes: include_str!("../config/routes.yaml"),
            controllers: Some(controller::declare),
            twig: Some(declarations::twig),
            templates: templates::TEMPLATES,
            functions: templates::FUNCTIONS,
            ..Code::default()
        },
        ..Extension::default()
    }
}
