//! Port of `src/Entity/Field/*.php`: the types of fields of Bolt, and those of
//! the extensions `bolt/article` and `bolt/redactor`, which each new site has.

use std::sync::Arc;

use crate::entity::field::kind::{FieldKind, Role};

mod file;
mod repeater;
mod scalar;
pub mod select;

/// The full name of a class of `src/Entity/Field`.
macro_rules! class {
    ($name:literal) => {
        concat!("Bolt\\Entity\\Field\\", $name)
    };
}
use class;

/// A type that only has a name and interfaces.
struct Plain {
    class: &'static str,
    name: &'static str,
    roles: &'static [Role],
}

impl FieldKind for Plain {
    fn class(&self) -> &'static str {
        self.class
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn roles(&self) -> &'static [Role] {
        self.roles
    }
}

const PLAIN: [Plain; 5] = [
    Plain {
        class: class!("BlockField"),
        name: "block",
        roles: &[],
    },
    Plain {
        class: class!("EmailField"),
        name: "email",
        roles: &[Role::ScalarCastable],
    },
    Plain {
        class: class!("HtmlField"),
        name: "html",
        roles: &[Role::Excerptable],
    },
    Plain {
        class: class!("TextField"),
        name: "text",
        roles: &[Role::Excerptable],
    },
    Plain {
        class: class!("TextareaField"),
        name: "textarea",
        roles: &[Role::Excerptable],
    },
];

/// All types.
pub(super) fn all() -> Vec<Arc<dyn FieldKind>> {
    let mut all: Vec<Arc<dyn FieldKind>> = Vec::new();
    for kind in PLAIN {
        all.push(Arc::new(kind));
    }
    all.push(Arc::new(scalar::Checkbox));
    all.push(Arc::new(scalar::Date));
    all.push(Arc::new(scalar::Embed));
    all.push(Arc::new(scalar::Hidden));
    all.push(Arc::new(scalar::Markdown));
    all.push(Arc::new(scalar::Number));
    all.push(Arc::new(scalar::Slug));
    all.push(Arc::new(scalar::DATA));
    all.push(Arc::new(scalar::TEMPLATE_SELECT));
    all.push(Arc::new(scalar::ARTICLE));
    all.push(Arc::new(scalar::REDACTOR));
    all.push(Arc::new(file::FILE));
    all.push(Arc::new(file::IMAGE));
    all.push(Arc::new(file::FILE_LIST));
    all.push(Arc::new(file::IMAGE_LIST));
    all.push(Arc::new(select::Select));
    all.push(Arc::new(repeater::Collection));
    all.push(Arc::new(repeater::Set));
    all
}
