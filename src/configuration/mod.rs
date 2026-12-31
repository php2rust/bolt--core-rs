//! Port of `src/Configuration/Config.php`: the configuration of a site.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{env, fs};

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};

pub mod content;
pub mod environment;
pub mod parser;
pub mod path_resolver;

use crate::configuration::parser::{
    Files, content_types, general, menu, permissions, taxonomy, theme,
};
use crate::configuration::path_resolver::PathResolver;
use crate::error::ConfigurationError;
use crate::support::arr;

/// What Bolt has in `services.yaml` and in the environment.
#[derive(Clone, Debug)]
pub struct SiteOptions {
    /// The folder of the site.
    pub project: PathBuf,
    /// The folder of the public files, in the folder of the site.
    pub public_folder: String,
    /// The locale of the site.
    pub default_locale: String,
    /// All locales of the site, with `|` between them.
    pub locales: String,
    /// The variables of the environment, with those of the `.env` files.
    pub environment: BTreeMap<String, String>,
}

/// The configuration of a site: the files of `config/bolt` and of the theme.
#[derive(Debug)]
pub struct Config {
    data: PhpArray,
    paths: PathResolver,
    environment: BTreeMap<String, String>,
    timestamps: Vec<(PathBuf, Option<SystemTime>)>,
}

impl Config {
    /// `parseConfig()`: reads all files.
    pub fn load(options: &SiteOptions) -> Result<Self, ConfigurationError> {
        let folder = options
            .environment
            .get("BOLT_CONFIG_FOLDER")
            .filter(|folder| !folder.is_empty())
            .map_or("config/bolt", String::as_str);
        let mut files = Files::new(options.project.join(folder));
        let general = general::parse(&mut files)?;
        let taxonomies = taxonomy::parse(&mut files)?;
        let content_types = content_types::parse(
            &mut files,
            &general,
            &options.default_locale,
            &options.locales,
        )?;
        let menu = menu::parse(&mut files)?;
        let paths = PathResolver::new(
            &options.project.to_string_lossy(),
            &arr::text_of(&general, "theme"),
            &options.public_folder,
        )?;
        let theme = theme::parse(&mut files, Path::new(&paths.resolve("theme")?))?;
        let permissions = permissions::parse(&mut files)?;
        let timestamps = files
            .parsed()
            .iter()
            .map(|path| (path.clone(), modified(path)))
            .collect();
        Ok(Self {
            data: php_array![
                "general" => general,
                "taxonomies" => taxonomies,
                "contenttypes" => content_types,
                "menu" => menu,
                "theme" => theme,
                "permissions" => permissions,
            ],
            paths,
            environment: options.environment.clone(),
            timestamps,
        })
    }

    /// Whether a file is different from the one that was read.
    pub fn is_outdated(&self) -> bool {
        self.timestamps
            .iter()
            .any(|(path, time)| modified(path) != *time)
    }

    /// `get()`: the setting at a path such as `general/theme`. A value such as
    /// `%env(NAME)%` comes from the environment.
    pub fn get(&self, path: &str) -> Option<Value> {
        let value = arr::get(&self.data, path)?;
        let Value::String(text) = value else {
            return Some(value.clone());
        };
        let text = text.to_string_lossy();
        let Some((name, has_default)) = env_name(&text) else {
            return Some(value.clone());
        };
        let found = self
            .environment
            .get(name)
            .cloned()
            .or_else(|| env::var(name).ok());
        match found {
            Some(found) if !has_default || Value::from(found.as_str()).is_truthy() => {
                Some(found.into())
            }
            None if !has_default => Some(value.clone()),
            _ => None,
        }
    }

    /// The setting at `path` as a text, `""` when there is none.
    pub fn text(&self, path: &str) -> String {
        self.get(path).as_ref().map_or_default(arr::text)
    }

    /// Whether the setting at `path` is on.
    pub fn is_on(&self, path: &str) -> bool {
        self.get(path).is_some_and(|value| value.is_truthy())
    }

    /// `has()`.
    pub fn has(&self, path: &str) -> bool {
        arr::get(&self.data, path).is_some()
    }

    /// `getMaxUpload()`: the largest size of a file in bytes. PHP has two more
    /// settings for it, in `php.ini`.
    pub fn max_upload(&self) -> i64 {
        let size = self.text("general/accept_upload_size");
        size_to_bytes(if size.is_empty() { "8M" } else { &size })
    }

    /// `ConfigTrait::getConfig()` of an extension: its files in
    /// `config/extensions`, `None` when there is none.
    pub fn extension(&self, name: &str) -> Result<Option<PhpArray>, ConfigurationError> {
        let mut files = Files::new(self.paths.resolve("extensions_config")?);
        let main = files.read_optional(format!("{name}.yaml"))?;
        let local = files.read_optional(format!("{name}_local.yaml"))?;
        Ok(match (main, local) {
            (Some(main), Some(local)) => Some(PhpArray::merge(&[&main, &local])),
            (main, local) => main.or(local),
        })
    }

    /// All settings.
    pub const fn data(&self) -> &PhpArray {
        &self.data
    }

    /// `getPath()` and `getPaths()`: the folders of the site.
    pub const fn paths(&self) -> &PathResolver {
        &self.paths
    }

    /// `getContentType()`: a content type by one of its names.
    pub fn content_type(&self, name: &str) -> Option<&PhpArray> {
        self.find(
            "contenttypes",
            name,
            &["singular_slug", "name", "singular_name"],
        )
    }

    /// `getTaxonomy()`: a taxonomy by one of its names.
    pub fn taxonomy(&self, name: &str) -> Option<&PhpArray> {
        self.find(
            "taxonomies",
            name,
            &["slug", "singular_slug", "name", "singular_name"],
        )
    }

    fn find(&self, section: &str, name: &str, properties: &[&str]) -> Option<&PhpArray> {
        let name = name.trim();
        if let Some(Value::Array(found)) = arr::get(&self.data, &format!("{section}/{name}")) {
            return Some(found);
        }
        let Value::Array(all) = arr::get(&self.data, section)? else {
            return None;
        };
        properties.iter().find_map(|property| {
            all.values().find_map(|item| match item {
                Value::Array(item) if arr::text_of(item, property) == name => Some(item),
                _ => None,
            })
        })
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|data| data.modified()).ok()
}

/// The name in `%env(NAME)%` or `%env(default::NAME)%`, and whether it has
/// the word `default`.
fn env_name(text: &str) -> Option<(&str, bool)> {
    let (_, rest) = text.split_once("%env(")?;
    let (name, _) = rest.split_once(")%")?;
    let (name, has_default) = name
        .strip_prefix("default::")
        .map_or((name, false), |name| (name, true));
    let is_name = !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_');
    is_name.then_some((name, has_default))
}

/// `Config::convertPHPSizeToBytes()`: the bytes of a size such as `8M`.
pub fn size_to_bytes(size: &str) -> i64 {
    let power = match size.chars().last().map(|c| c.to_ascii_uppercase()) {
        Some('K') => 1,
        Some('M') => 2,
        Some('G') => 3,
        Some('T') => 4,
        Some('P') => 5,
        _ => 0,
    };
    let digits: String = size
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<i64>().unwrap_or_default() * 1024_i64.pow(power)
}
