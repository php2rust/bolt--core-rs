//! The variables of the environment, as `symfony/runtime` reads them from the
//! `.env` files.

use std::collections::BTreeMap;
use std::path::Path;

use php2rs_compatibility_tools::value::Thrown;
use symfony_dotenv::{Dotenv, Globals};

use crate::entity::Outcome;
use crate::support::arr;

/// Reads the variables of the process and those of `.env`, `.env.local` and
/// the other files in the folder of a site.
pub fn load(project: &Path) -> Outcome<BTreeMap<String, String>> {
    let mut globals = Globals::from_process(true);
    let path = project.join(".env");
    Dotenv::new()
        .boot_env(
            &mut globals,
            &path.to_string_lossy(),
            "dev",
            &["test"],
            false,
        )
        .map_err(|error| {
            Thrown::new(
                "Symfony\\Component\\Dotenv\\Exception\\PathException",
                error.to_string(),
                0,
            )
        })?;
    let variables = &globals.env;
    let variables = variables.iter();
    Ok(variables
        .map(|(name, value)| (arr::key_text(name), arr::text(value)))
        .collect())
}

/// `%env(resolve:NAME)%`: a variable that can contain the folder of the site.
pub fn resolve(value: &str, project: &Path) -> String {
    value.replace("%kernel.project_dir%", &project.to_string_lossy())
}
