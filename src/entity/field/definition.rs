//! Port of `src/Configuration/Content/FieldType.php`: the definition of one
//! field.

use std::sync::LazyLock;

use php2rs_compatibility_tools::value::{PhpArray, Value};

use crate::configuration::parser::field::field_defaults;
use crate::support::arr;

/// `defaults()`. The file is a part of the program, so it can be read.
static DEFAULTS: LazyLock<PhpArray> = LazyLock::new(|| field_defaults().unwrap_or_default());

/// `new FieldType($items)`: the items with the defaults.
fn with_defaults(items: &PhpArray) -> PhpArray {
    // A definition that has them already, in the same place.
    if items.len() >= DEFAULTS.len() && DEFAULTS.keys().eq(items.keys().take(DEFAULTS.len())) {
        return items.clone();
    }
    PhpArray::merge(&[&DEFAULTS, items])
}

/// `mock()`: a definition that is not from a content type.
pub fn from_items(name: &str, mut items: PhpArray) -> PhpArray {
    items.insert("name", name.into());
    with_defaults(&items)
}

/// `factory()`: the definition of the field `name` in a content type.
/// `parents` are the names of the fields around it, the outer one first.
pub fn from_content_type(name: &str, content_type: &PhpArray, parents: &[String]) -> PhpArray {
    let mut definition = content_type.clone();
    for parent in parents {
        if let Some(Value::Array(fields)) = arr::isset(&definition, "fields") {
            definition = arr::isset(fields, parent).map_or_default(arr::cast);
        }
    }
    let fields = arr::isset(&definition, "fields").map_or_default(arr::cast);
    with_defaults(&arr::isset(&fields, name).map_or_default(arr::cast))
}
