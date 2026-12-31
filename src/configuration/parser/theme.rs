//! Port of `src/Configuration/Parser/ThemeParser.php`.

use std::path::Path;

use php2rs_compatibility_tools::value::PhpArray;

use crate::configuration::parser::Files;
use crate::error::ConfigurationError;
use crate::support::arr;

/// `parse()`: the file `theme.yaml` in the folder of the theme.
pub fn parse(files: &mut Files, theme: &Path) -> Result<PhpArray, ConfigurationError> {
    let mut config = files
        .read_optional(theme.join("theme.yaml"))?
        .unwrap_or_default();
    // The theme itself.
    arr::set_default(&mut config, "template_directory", "./");
    Ok(config)
}
