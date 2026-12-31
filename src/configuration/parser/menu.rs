//! Port of `src/Configuration/Parser/MenuParser.php`.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};

use crate::configuration::parser::Files;
use crate::error::ConfigurationError;
use crate::support::arr;

/// `parse()`: the file `menu.yaml`.
pub fn parse(files: &mut Files) -> Result<PhpArray, ConfigurationError> {
    let content = files.read("menu.yaml")?;
    Ok(content
        .iter()
        .filter_map(|(key, items)| match items {
            Value::Array(items) => Some((key.clone(), Value::Array(parse_items(items)))),
            _ => None,
        })
        .collect())
}

fn parse_items(items: &PhpArray) -> PhpArray {
    PhpArray::list(items.values().map(|item| Value::Array(parse_item(item))))
}

fn parse_item(item: &Value) -> PhpArray {
    let base = php_array![
        "label" => "",
        "title" => "",
        "link" => "",
        "class" => "",
        "submenu" => Value::Null,
        "uri" => "",
    ];
    let mut item = PhpArray::merge(&[&base, &arr::cast(item)]);
    if let Some(Value::Array(submenu)) = arr::isset(&item, "submenu") {
        let submenu = parse_items(submenu);
        item.insert("submenu", Value::Array(submenu));
    }
    // The old name of `link`.
    let has_link =
        !matches!(arr::isset(&item, "link"), Some(Value::String(link)) if link.is_empty());
    if !arr::is_empty(&item, "path") && !has_link {
        let path = arr::isset(&item, "path").cloned().unwrap_or_default();
        item.insert("link", path);
    }
    item
}
