//! Port of `src/Exception/ConfigurationException.php`, with the errors of the
//! libraries that read the configuration.

use symfony_yaml::ParseException;
use thiserror::Error;

/// Why the configuration of a site could not be read.
#[derive(Debug, Error)]
pub enum ConfigurationError {
    /// `ConfigurationException`: a setting is missing or wrong.
    #[error("{0}")]
    Invalid(String),
    /// The file is not in the configuration folder.
    #[error("The file \"{0}\" does not exist.")]
    FileNotFound(String),
    /// The file is not correct YAML.
    #[error(transparent)]
    Yaml(#[from] ParseException),
}

impl ConfigurationError {
    /// `new ConfigurationException($message)`.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}
