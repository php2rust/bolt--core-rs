//! Port of `Metadata/Storage/TableMetadataStorage.php`: the table with the
//! versions that were run.

#![expect(
    clippy::future_not_send,
    reason = "the schema manager and the platforms of DBAL are not `Send`"
)]

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value, php_array};
use php2rs_doctrine_dbal::schema::name::{OptionallyQualifiedName, UnqualifiedName};
use php2rs_doctrine_dbal::schema::{
    AbstractSchemaManager, Column, ComparatorConfig, PrimaryKeyConstraint, Table, TableDiff,
};
use php2rs_doctrine_dbal::{Connection, Exception, ParameterTypes};

use crate::Result;
use crate::exception::{dbal, not_initialized, not_up_to_date};
use crate::plan::Direction;

const VERSION: &str = "version";
const EXECUTED_AT: &str = "executed_at";
const EXECUTION_TIME: &str = "execution_time";
/// The length of the column with the versions.
const VERSION_LENGTH: i64 = 191;

/// `ExecutedMigration`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Executed {
    pub version: String,
    /// When it was run, as the database gives it.
    pub at: Option<String>,
    /// The time that it took, in milliseconds.
    pub time: Option<i64>,
}

/// `ExecutionResult`: what the table keeps of a migration.
#[derive(Clone, Copy, Debug)]
pub struct Outcome<'a> {
    pub version: &'a str,
    pub direction: Direction,
    /// The time that it took. Without it, only the version is known, as with
    /// `migrations:version --add`.
    pub time: Option<i64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Storage<'a> {
    pub connection: &'a Connection,
    pub table: &'a str,
}

fn text(value: Option<&Value>) -> Option<String> {
    let value = value.filter(|value| !value.is_null())?;
    Some(value.to_php_string()?.to_string_lossy().into_owned())
}

fn now() -> String {
    DateTimeImmutable::now().format("Y-m-d H:i:s")
}

impl Storage<'_> {
    /// `getExpectedTable()`.
    fn expected(&self) -> std::result::Result<Table, Exception> {
        let column = |name: &str, kind: &str| {
            let editor = Column::editor().set_name(UnqualifiedName::unquoted(name)?);
            Ok::<_, Exception>(editor.set_type_name(kind))
        };
        let version = column(VERSION, "string")?.set_not_null(true);
        let key = PrimaryKeyConstraint::editor().set_unquoted_column_names(&[VERSION]);
        Table::editor()
            .set_name(OptionallyQualifiedName::unquoted(self.table, None)?)
            .add_column(version.set_length(Some(VERSION_LENGTH)).create()?)
            .add_column(
                column(EXECUTED_AT, "datetime_immutable")?
                    .set_not_null(false)
                    .create()?,
            )
            .add_column(
                column(EXECUTION_TIME, "integer")?
                    .set_not_null(false)
                    .create()?,
            )
            .add_primary_key_constraint(key.create()?)
            .create()
    }

    async fn exists(&self) -> std::result::Result<bool, Exception> {
        let schema = self.connection.create_schema_manager().await?;
        schema.tables_exist(&[self.table]).await
    }

    /// `needsUpdate()`: what is different from the table of this version.
    async fn difference(&self) -> std::result::Result<Option<TableDiff>, Exception> {
        let schema = self.connection.create_schema_manager().await?;
        let config = ComparatorConfig::default().with_report_modified_indexes(false);
        let comparator = schema.create_comparator_with(config).await?;
        let current = schema
            .introspect_table_by_unquoted_name(self.table, None)
            .await?;
        let difference = comparator.compare_tables(&current, &self.expected()?)?;
        Ok((!difference.is_empty()).then_some(difference))
    }

    /// `checkInitialization()`.
    async fn check(&self) -> Result<()> {
        if !self.exists().await.map_err(|error| dbal(&error))? {
            return Err(not_initialized());
        }
        let difference = self.difference().await.map_err(|error| dbal(&error))?;
        difference.map_or(Ok(()), |_| Err(not_up_to_date()))
    }

    /// `ensureInitialized()`: makes the table, or changes that of an older
    /// version of the package.
    pub async fn initialize(&self) -> Result<()> {
        let made = async {
            let schema = self.connection.create_schema_manager().await?;
            if !self.exists().await? {
                return schema.create_table(&self.expected()?).await;
            }
            match self.difference().await? {
                Some(difference) => schema.alter_table(&difference).await,
                None => Ok(()),
            }
        };
        made.await.map_err(|error| dbal(&error))
    }

    /// `getExecutedMigrations()`, in the order of the versions.
    pub async fn executed(&self) -> Result<Vec<Executed>> {
        if !self.exists().await.map_err(|error| dbal(&error))? {
            return Ok(Vec::new());
        }
        self.check().await?;
        let query = format!("SELECT * FROM {}", self.table);
        let (parameters, types) = (PhpArray::new(), ParameterTypes::new());
        let rows = self
            .connection
            .fetch_all_associative(&query, &parameters, &types);
        let rows = rows.await.map_err(|error| dbal(&error))?;
        let mut executed: Vec<Executed> = rows
            .iter()
            .map(|row| Executed {
                version: text(row.get(&Key::from(VERSION))).unwrap_or_default(),
                at: text(row.get(&Key::from(EXECUTED_AT))).filter(|at| !at.is_empty()),
                time: text(row.get(&Key::from(EXECUTION_TIME))).and_then(|time| time.parse().ok()),
            })
            .collect();
        executed.sort_by(|a, b| a.version.cmp(&b.version));
        Ok(executed)
    }

    /// `complete()`: writes that a migration was run.
    pub async fn complete(&self, outcome: &Outcome<'_>) -> Result<()> {
        self.check().await?;
        let types = ParameterTypes::new();
        let done = async {
            if outcome.direction == Direction::Down {
                let criteria = php_array![VERSION => outcome.version];
                return self.connection.delete(self.table, &criteria, &types).await;
            }
            let row = php_array![
                VERSION => outcome.version,
                EXECUTED_AT => outcome.time.map_or(Value::Null, |_| now().into()),
                EXECUTION_TIME => outcome.time.map_or(Value::Null, Value::from),
            ];
            self.connection.insert(self.table, &row, &types).await
        };
        done.await.map(|_| ()).map_err(|error| dbal(&error))
    }

    /// `getSql()`: what [`Self::complete`] does, as statements for a file.
    pub async fn sql(&self, outcome: &Outcome<'_>) -> Result<Vec<String>> {
        let Outcome { version, .. } = outcome;
        let quote = async |text: &str| {
            let quoted = self.connection.quote(text.as_bytes()).await;
            let quoted = quoted.map_err(|error| dbal(&error))?;
            Ok::<_, Thrown>(quoted.to_string_lossy().into_owned())
        };
        let (name, table) = (quote(version).await?, self.table);
        let statement = match outcome.direction {
            Direction::Down => format!("DELETE FROM {table} WHERE {VERSION} = {name}"),
            Direction::Up => format!(
                "INSERT INTO {table} ({VERSION}, {EXECUTED_AT}, {EXECUTION_TIME}) \
                 VALUES ({name}, {}, 0)",
                quote(&now()).await?
            ),
        };
        let comment = format!("-- Version {version} update table metadata");
        Ok(vec![comment, statement])
    }

    /// `reset()`: forgets all versions.
    pub async fn reset(&self) -> Result<()> {
        self.check().await?;
        let statement = format!("DELETE FROM {} WHERE 1 = 1", self.table);
        let (parameters, types) = (PhpArray::new(), ParameterTypes::new());
        let done = self
            .connection
            .execute_statement(&statement, &parameters, &types);
        done.await.map(|_| ()).map_err(|error| dbal(&error))
    }
}

/// The name of the database, without the schema of the platform.
pub async fn database_name(connection: &Connection) -> Result<Option<String>> {
    let name = connection.get_database().await;
    let name = name.map_err(|error| dbal(&error))?;
    Ok(text(name.as_ref()).filter(|name| !name.is_empty()))
}
