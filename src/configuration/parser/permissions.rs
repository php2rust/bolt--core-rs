//! Port of `src/Configuration/Parser/PermissionsParser.php`.

use php2rs_compatibility_tools::value::PhpArray;

use crate::configuration::parser::{Files, defaults};
use crate::error::ConfigurationError;
use crate::support::arr;

/// `parse()`: the file `permissions.yaml`.
pub fn parse(files: &mut Files) -> Result<PhpArray, ConfigurationError> {
    let defaults = defaults(include_str!("permissions.yaml"))?;
    Ok(arr::replace_recursive(
        &defaults,
        &files.read("permissions.yaml")?,
    ))
}
