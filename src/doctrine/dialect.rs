//! Port of `src/Doctrine/JsonHelper.php` and `Version.php`: what is different
//! between the databases. All versions that the ported DBAL supports have
//! functions for JSON.

use php2rs_doctrine_dbal::platforms::AbstractPlatform;
use php2rs_doctrine_orm::entity_manager_interface::EntityManagerInterface;

/// The kind of a database.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// `SQLite`.
    Sqlite,
    /// `MySQL` and `MariaDB`.
    MySql,
    /// `PostgreSQL`.
    PostgreSql,
}

impl Dialect {
    /// The kind of the database of an entity manager.
    pub fn of(manager: &dyn EntityManagerInterface) -> Self {
        Self::of_platform(manager.get_platform())
    }

    /// The kind of a platform.
    pub fn of_platform(platform: &dyn AbstractPlatform) -> Self {
        let class = platform.class();
        if class.contains("SQLite") {
            Self::Sqlite
        } else if class.contains("PostgreSQL") {
            Self::PostgreSql
        } else {
            Self::MySql
        }
    }

    /// `JsonHelper::wrapJsonFunction()`: the DQL for the first text in the
    /// JSON list `path`.
    pub fn first_text(self, path: &str) -> String {
        match self {
            Self::PostgreSql => format!("JSON_GET_TEXT({path}, 0)"),
            Self::MySql => format!("CAST(JSON_UNQUOTE(JSON_EXTRACT({path}, '$[0]')) AS CHAR)"),
            Self::Sqlite => format!("JSON_EXTRACT({path}, '$[0]')"),
        }
    }

    /// `JsonHelper::wrapJsonSearch()`: the DQL to compare the JSON list `path`
    /// with the parameter `name`. In `MySQL` it is the complete condition.
    pub fn search(self, path: &str, name: &str) -> String {
        match self {
            Self::MySql if name != "slug" => {
                format!("JSON_SEARCH(JSON_UNQUOTE({path}), 'one', :{name}) IS NOT NULL")
            }
            _ => self.first_text(path),
        }
    }
}
