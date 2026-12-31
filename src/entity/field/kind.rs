//! The types of fields. PHP has a child class of `Field` for each type; here
//! each one is a [`FieldKind`] that says where it is different from `Field`.
//! Another package adds a type with [`register`].

use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use php2rs_compatibility_tools::value::{PhpArray, Value};

use super::Field;
use crate::entity::content::Content;
use crate::entity::{Entity, Outcome};
use crate::support::str;

/// The interfaces of `src/Entity` that a type of field can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// `Excerptable`: its text can be a part of an excerpt.
    Excerptable,
    /// `ScalarCastable`: a template gets its value, not the field.
    ScalarCastable,
    /// `RawPersistable`: its value is stored without a clean-up.
    RawPersistable,
    /// `ListFieldInterface`: its value is a list of fields.
    List,
    /// `FieldParentInterface`: other fields have it as their parent.
    Parent,
    /// `MediaAwareInterface`: it can have an entry of the media library.
    MediaAware,
    /// `Countable`.
    Countable,
    /// `Iterator`.
    Iterator,
}

impl Role {
    /// The name of the PHP interface.
    pub const fn interface(self) -> &'static str {
        match self {
            Self::Excerptable => "Bolt\\Entity\\Field\\Excerptable",
            Self::ScalarCastable => "Bolt\\Entity\\Field\\ScalarCastable",
            Self::RawPersistable => "Bolt\\Entity\\Field\\RawPersistable",
            Self::List => "Bolt\\Entity\\ListFieldInterface",
            Self::Parent => "Bolt\\Entity\\FieldParentInterface",
            Self::MediaAware => "Bolt\\Entity\\Field\\MediaAwareInterface",
            Self::Countable => "Countable",
            Self::Iterator => "Iterator",
        }
    }
}

/// A type of field: a child class of `Bolt\Entity\Field`. A method that a type
/// does not have is that of `Field`.
pub trait FieldKind: Send + Sync {
    /// The PHP class.
    fn class(&self) -> &'static str;

    /// The name of the type, `static::TYPE`.
    fn name(&self) -> &'static str;

    /// The interfaces of the class.
    fn roles(&self) -> &'static [Role] {
        &[]
    }

    /// Registers the methods that only this type has.
    fn register_methods(&self) {}

    /// Completes the definition of a field.
    fn complete_definition(&self, _definition: &mut PhpArray) {}

    /// `getValue()`.
    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        field.stored_value()
    }

    /// `setValue()`.
    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        field.store(&value)
    }

    /// `getParsedValue()`.
    fn parsed_value(&self, field: &Field) -> Outcome<Value> {
        field.plain_parsed_value()
    }

    /// `getTwigValue()`.
    fn twig_value(&self, field: &Field) -> Outcome<Value> {
        field.plain_twig_value()
    }

    /// `getApiValue()`.
    fn api_value(&self, field: &Field) -> Outcome<Value> {
        field.plain_api_value()
    }

    /// `getDefaultValue()`.
    fn default_value(&self, field: &Field) -> Outcome<Value> {
        field.defined_default()
    }

    /// `getValueForEditor()`, which only a set has.
    fn values_for_editor(&self, field: &Field) -> Outcome<PhpArray> {
        field.values()
    }

    /// `__toString()`.
    fn text(&self, field: &Field) -> Outcome<String> {
        field.plain_text()
    }

    /// `isTranslatable()`.
    fn is_translatable(&self, field: &Field) -> Outcome<bool> {
        field.is_localized()
    }

    /// `setLocale()`.
    fn set_locale(&self, field: &Field, locale: Option<&str>) -> Outcome<()> {
        field.set_own_locale(locale)
    }

    /// `setContent()`.
    fn set_content(&self, field: &Field, content: Option<&Content>) -> Outcome<()> {
        field.set_own_content(content)
    }
}

/// `Field` itself.
struct Generic;

impl FieldKind for Generic {
    fn class(&self) -> &'static str {
        Field::CLASS
    }

    fn name(&self) -> &'static str {
        "generic"
    }
}

type Kind = Arc<dyn FieldKind>;

static KINDS: LazyLock<RwLock<Vec<Kind>>> = LazyLock::new(|| RwLock::new(super::kinds::all()));
static GENERIC: LazyLock<Kind> = LazyLock::new(|| Arc::new(Generic));

/// Adds a type of field. It takes the place of a type with the same class.
pub fn register(kind: Kind) {
    let mut kinds = KINDS.write().unwrap_or_else(PoisonError::into_inner);
    kinds.retain(|known| known.class() != kind.class());
    kinds.push(kind);
}

/// All types, without `Field` itself.
pub fn all() -> Vec<Kind> {
    KINDS.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The type of the objects of `class`.
pub fn of_class(class: &str) -> Kind {
    let kinds = KINDS.read().unwrap_or_else(PoisonError::into_inner);
    kinds
        .iter()
        .find(|kind| kind.class() == class)
        .map_or_else(|| Arc::clone(&GENERIC), Arc::clone)
}

/// Whether there is a type with this name.
pub fn exists(name: &str) -> bool {
    !Arc::ptr_eq(&of_name(name), &GENERIC)
}

/// `FieldRepository::getFieldClassname()`: the first type whose class ends
/// with the name of the type and `Field`.
pub fn of_name(name: &str) -> Kind {
    let suffix = format!("{}Field", str::ucwords(name));
    let kinds = KINDS.read().unwrap_or_else(PoisonError::into_inner);
    kinds
        .iter()
        .find(|kind| kind.class().ends_with(&suffix))
        .map_or_else(|| Arc::clone(&GENERIC), Arc::clone)
}
