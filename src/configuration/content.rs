//! Port of `src/Configuration/Content/ContentType.php` and `TaxonomyType.php`:
//! finds the definition of a content type or of a taxonomy.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};

use crate::support::arr;

/// `ContentType::factory()`.
pub fn content_type(name: &str, types: &PhpArray) -> PhpArray {
    find(name, types).unwrap_or_else(|| {
        let mut definition = virtual_type(name);
        definition.insert("locales", PhpArray::new().into());
        definition.insert("fields", PhpArray::new().into());
        definition
    })
}

/// `TaxonomyType::factory()`.
pub fn taxonomy_type(name: &str, types: &PhpArray) -> PhpArray {
    find(name, types).unwrap_or_else(|| virtual_type(name))
}

/// The definition with this slug or singular slug.
fn find(name: &str, types: &PhpArray) -> Option<PhpArray> {
    let by_slug = arr::isset(types, name);
    let mut all = types.values();
    match by_slug
        .or_else(|| all.find(|item| arr::text_of(&arr::cast(item), "singular_slug") == name))?
    {
        Value::Array(definition) => Some(definition.clone()),
        _ => None,
    }
}

/// A definition that is not in the configuration.
fn virtual_type(name: &str) -> PhpArray {
    php_array![
        "name" => name,
        "slug" => name,
        "singular_slug" => name,
        "singular_name" => name,
        "virtual" => true,
    ]
}
