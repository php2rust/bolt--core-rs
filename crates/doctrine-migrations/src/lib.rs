//! Port of `doctrine/migrations`: versions of the tables of a database, with
//! commands that make, run and list them.
//!
//! The difference to PHP: a migration is an SQL file and not a class. See
//! [`migration`] for its form. The table with the versions that were run is
//! that of PHP, with the same names, so a database can change between the two.

mod blocking;
pub mod command;
mod exception;
mod generator;
pub mod migration;
mod migrator;
mod plan;
mod storage;

use std::fmt;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use php2rs_compatibility_tools::value::Thrown;
use php2rs_doctrine_dbal::Connection;
use php2rs_doctrine_dbal::schema::Schema;

/// What a function of the port gives.
pub type Result<T> = std::result::Result<T, Thrown>;

/// Makes the schema that the application needs: that of its entities.
pub type SchemaProvider = Arc<dyn Fn() -> SchemaFuture + Send + Sync>;

/// The schema, when the connection has given what it needs.
pub type SchemaFuture = Pin<Box<dyn Future<Output = Result<Schema>>>>;

/// `Configuration`: where the migrations are, and what the table is.
#[derive(Clone, Debug)]
pub struct Configuration {
    /// The namespace of `migrations_paths`: the first part of the names of the
    /// versions, such as `DoctrineMigrations`.
    pub namespace: String,
    /// The folder with the SQL files.
    pub folder: PathBuf,
    /// The table with the versions that were run.
    pub table: String,
    /// `all_or_nothing`: whether one transaction has all migrations.
    pub all_or_nothing: bool,
}

impl Configuration {
    /// The configuration that the bundle has when it gives only one path.
    pub fn new(namespace: impl Into<String>, folder: impl Into<PathBuf>) -> Self {
        Self {
            namespace: namespace.into(),
            folder: folder.into(),
            table: "doctrine_migration_versions".to_owned(),
            all_or_nothing: false,
        }
    }
}

/// `DependencyFactory`: what all commands use.
#[derive(Clone)]
pub struct Migrations {
    pub(crate) connection: Arc<Connection>,
    pub(crate) configuration: Configuration,
    pub(crate) schema: SchemaProvider,
}

impl Migrations {
    pub const fn new(
        connection: Arc<Connection>,
        configuration: Configuration,
        schema: SchemaProvider,
    ) -> Self {
        Self {
            connection,
            configuration,
            schema,
        }
    }
}

impl fmt::Debug for Migrations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Migrations")
            .field("configuration", &self.configuration)
            .finish_non_exhaustive()
    }
}
