//! Port of `src/Configuration/Parser/GeneralParser.php`.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};

use crate::configuration::parser::{Files, defaults};
use crate::error::ConfigurationError;
use crate::support::arr;

/// `parse()`: the file `config.yaml`, with the changes of `config_local.yaml`.
pub fn parse(files: &mut Files) -> Result<PhpArray, ConfigurationError> {
    let defaults = defaults(include_str!("general.yaml"))?;
    let config = files.read("config.yaml")?;
    let local = files
        .read_optional("config_local.yaml")?
        .unwrap_or_default();
    let mut general = arr::replace_recursive(&defaults, &arr::replace_recursive(&config, &local));

    arr::set_default(&mut general, "date_format", "F j, Y H:i");
    arr::set_default(&mut general, "timezone", "UTC");
    arr::set_default(
        &mut general,
        "curl_options",
        php_array!["verify_peer" => true],
    );
    let enable = match arr::isset(&general, "query_search") {
        None => Some(true),
        // The format of Bolt 4.
        Some(Value::Bool(enable)) => Some(*enable),
        Some(_) => None,
    };
    if let Some(enable) = enable {
        let search = php_array!["enable" => enable, "ignore_empty" => false];
        general.insert("query_search", search.into());
    }
    for page in [
        "notfound",
        "maintenance",
        "forbidden",
        "internal_server_error",
    ] {
        let value = general.get_bytes(page.as_bytes()).cloned();
        match value {
            Some(Value::Array(_)) => {}
            value => general.insert(page, PhpArray::list([value.unwrap_or_default()]).into()),
        }
    }
    Ok(general)
}
