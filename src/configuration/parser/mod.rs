//! Port of `src/Configuration/Parser/BaseParser.php`: one module for each file
//! in the configuration folder of a site.

use std::path::{Path, PathBuf};

use php2rs_compatibility_tools::value::{Key, PhpArray, Value};
use symfony_yaml::Flags;

use crate::error::ConfigurationError;

pub mod content_types;
pub mod field;
pub mod general;
pub mod menu;
pub mod permissions;
pub mod taxonomy;
pub mod theme;

/// Reads the YAML files of a configuration folder and remembers which ones.
#[derive(Debug)]
pub struct Files {
    folder: PathBuf,
    parsed: Vec<PathBuf>,
}

impl Files {
    /// The configuration files in `folder`.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
            parsed: Vec::new(),
        }
    }

    /// `getParsedFilenames()`.
    pub fn parsed(&self) -> &[PathBuf] {
        &self.parsed
    }

    /// `parseConfigYaml()`: the content of a file that must exist.
    pub fn read(&mut self, name: impl AsRef<Path>) -> Result<PhpArray, ConfigurationError> {
        let path = self.folder.join(name);
        self.read_optional(&path)?
            .ok_or_else(|| ConfigurationError::FileNotFound(path.display().to_string()))
    }

    /// `parseConfigYaml()` with `$ignoreMissing`: `None` when there is no such
    /// file.
    pub fn read_optional(
        &mut self,
        name: impl AsRef<Path>,
    ) -> Result<Option<PhpArray>, ConfigurationError> {
        let path = self.folder.join(name);
        if !path.is_file() {
            return Ok(None);
        }
        let mut content = match symfony_yaml::parse_file(&path.to_string_lossy(), Flags::default())?
        {
            Value::Array(content) => content,
            Value::Null => PhpArray::new(),
            other => PhpArray::list([other]),
        };
        // The repeated nodes are only for the parser.
        content.remove(&Key::from("__nodes"));
        self.parsed.push(path);
        Ok(Some(content))
    }
}

/// The defaults of a file, which are a YAML file of this crate.
pub fn defaults(yaml: &str) -> Result<PhpArray, ConfigurationError> {
    match symfony_yaml::parse(yaml.as_bytes(), Flags::default())? {
        Value::Array(defaults) => Ok(defaults),
        _ => Ok(PhpArray::new()),
    }
}
