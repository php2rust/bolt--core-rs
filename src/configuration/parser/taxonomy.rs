//! Port of `src/Configuration/Parser/TaxonomyParser.php`.

use php2rs_compatibility_tools::value::{Key, PhpArray, Value};

use crate::configuration::parser::Files;
use crate::error::ConfigurationError;
use crate::support::{arr, str};

/// `parse()`: the file `taxonomy.yaml`.
pub fn parse(files: &mut Files) -> Result<PhpArray, ConfigurationError> {
    Ok(files
        .read("taxonomy.yaml")?
        .iter()
        .map(|(key, taxonomy)| {
            let taxonomy = parse_taxonomy(arr::cast(taxonomy));
            (key.clone(), Value::Array(taxonomy))
        })
        .collect())
}

fn parse_taxonomy(mut taxonomy: PhpArray) -> PhpArray {
    if arr::isset(&taxonomy, "name").is_none() {
        let name = title(&arr::text_of(&taxonomy, "slug"));
        taxonomy.insert("name", name.into());
    }
    if arr::isset(&taxonomy, "slug").is_none() {
        let slug = str::slug(&arr::text_of(&taxonomy, "name"));
        taxonomy.insert("slug", slug.into());
    }
    if arr::isset(&taxonomy, "singular_name").is_none() {
        let slug = arr::isset(&taxonomy, "singular_slug").or_else(|| arr::isset(&taxonomy, "slug"));
        let name = title(&slug.map_or_default(arr::text));
        taxonomy.insert("singular_name", name.into());
    }
    if arr::isset(&taxonomy, "singular_slug").is_none() {
        let slug = str::slug(&arr::text_of(&taxonomy, "singular_name"));
        taxonomy.insert("singular_slug", slug.into());
    }
    arr::set_default(&mut taxonomy, "has_sortorder", false);
    arr::set_default(&mut taxonomy, "allow_spaces", false);
    arr::set_default(&mut taxonomy, "required", false);
    arr::set_default(&mut taxonomy, "behaves_like", "tags");
    arr::set_default(&mut taxonomy, "prefix", "");
    arr::set_default(&mut taxonomy, "postfix", "");

    let behaves_like = arr::text_of(&taxonomy, "behaves_like");
    let is_multiple = match behaves_like.as_str() {
        "grouping" => false,
        "tags" => true,
        _ => matches!(arr::isset(&taxonomy, "multiple"), Some(Value::Bool(true))),
    };
    taxonomy.insert("multiple", is_multiple.into());
    let options = match arr::isset(&taxonomy, "options") {
        Some(Value::Array(options)) => parse_options(options),
        _ => PhpArray::new(),
    };
    taxonomy.insert("options", options.into());
    // A setting of the file for `tagcloud` is not used: this is what Bolt does.
    let has_tag_cloud = behaves_like == "tags" && arr::isset(&taxonomy, "tagcloud").is_none();
    taxonomy.insert("tagcloud", has_tag_cloud.into());
    taxonomy
}

/// `news-items` becomes `News Items`.
fn title(slug: &str) -> String {
    str::ucwords(&str::humanize(slug).replace('-', " "))
}

/// The options with a slug as the key, also when the file has a list.
fn parse_options(options: &PhpArray) -> PhpArray {
    options
        .iter()
        .map(|(key, value)| {
            let name = match key {
                Key::Int(_) => arr::text(value),
                Key::Str(name) if is_numeric(name.as_bytes()) => arr::text(value),
                Key::Str(name) => name.to_string_lossy().into_owned(),
            };
            (Key::from(str::slug(&name)), value.clone())
        })
        .collect()
}

fn is_numeric(text: &[u8]) -> bool {
    php2rs_compatibility_tools::value::numeric::is_numeric(text)
}
