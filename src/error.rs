//! Port of `src/Exception/ConfigurationException.php`, with the errors of the
//! libraries that read the configuration.

use php2rs_compatibility_tools::value::Thrown;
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

impl From<ConfigurationError> for Thrown {
    fn from(error: ConfigurationError) -> Self {
        let class = "Bolt\\Exception\\ConfigurationException";
        Self::new(class, error.to_string(), 0)
    }
}

/// A field or a record that is used in a wrong way: a `RuntimeException` or an
/// `InvalidArgumentException` of PHP.
#[derive(Debug, Error)]
pub enum FieldError {
    /// The default value must be an array.
    #[error("Default value of field {name} is {kind} but it should be an array.")]
    DefaultIsNoArray {
        /// The name of the field.
        name: String,
        /// The PHP type of the default value.
        kind: &'static str,
    },
    /// The record has no field with this name.
    #[error("Content does not have '{0}' field")]
    Missing(String),
    /// The record has a field with this name.
    #[error("Content already has '{0}' field")]
    Duplicate(String),
    /// The content type has no field with this name.
    #[error(
        "Can't set Field '{field}' of '{slug}'. Make sure the Field is defined in the {name} ContentType."
    )]
    Undefined {
        /// The name of the field.
        field: String,
        /// The slug of the content type.
        slug: String,
        /// The name of the content type.
        name: String,
    },
    /// The record has no definition yet.
    #[error("Content not fully initialized")]
    NotInitialized,
    /// The content type has no locales.
    #[error("Content does not have locales defined")]
    NoLocales,
    /// The record of a relation has no definition yet.
    #[error("Owning Content not fully initialized")]
    NoOwner,
    /// The content type has no relation with this name.
    #[error("Invalid Relation name")]
    UnknownRelation,
    /// No site is open in this thread.
    #[error("There is no current site")]
    NoSite,
    /// The site has no request in this thread.
    #[error("There is no current request")]
    NoRequest,
}

impl FieldError {
    const fn class(&self) -> &'static str {
        match self {
            Self::Missing(_) | Self::Duplicate(_) | Self::NoOwner | Self::UnknownRelation => {
                "InvalidArgumentException"
            }
            Self::Undefined { .. } => "Exception",
            _ => "RuntimeException",
        }
    }
}

impl From<FieldError> for Thrown {
    fn from(error: FieldError) -> Self {
        Self::new(error.class(), error.to_string(), 0)
    }
}

/// A content query that cannot run.
#[derive(Debug, Error)]
pub enum QueryError {
    /// The site has no content type with this name.
    #[error(
        "Tried to get content from ContentType '{0}', but no ContentType by that name/slug exists."
    )]
    UnknownContentType(String),
    /// The text names no content type.
    #[error("The query '{0}' has no ContentType.")]
    NoContentType(String),
    /// The content type has no field with this name.
    #[error("The field '{0}' is not defined in the ContentType '{1}'.")]
    UnknownField(String, String),
    /// A value has both operators.
    #[error("Mixed && and || operators are not supported")]
    MixedOperators,
    /// A condition has more than one name.
    #[error("A condition for more than one name is not supported: '{0}'")]
    MoreKeys(String),
}

impl From<QueryError> for Thrown {
    fn from(error: QueryError) -> Self {
        let code = i64::from(matches!(error, QueryError::MixedOperators));
        Self::new("Exception", error.to_string(), code)
    }
}
