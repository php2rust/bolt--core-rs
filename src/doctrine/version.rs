//! Port of `src/Doctrine/Version.php`: what the database is and can do.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::PhpArray;
use php2rs_doctrine_dbal::ParameterTypes;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;

use crate::doctrine::Manager;
use crate::doctrine::dialect::Dialect;
use crate::entity::{Content, Entity, Outcome};

/// `getPlatform()`.
pub fn platform(manager: &Manager) -> Outcome<PhpArray> {
    let connection = manager.get_connection();
    let version = connection.get_server_version();
    let version = run_now(async { version.await.map_err(|error| from_dbal(&error)) })?;
    let driver = match Dialect::of(&**manager) {
        Dialect::Sqlite => "sqlite",
        Dialect::MySql => "mysql",
        Dialect::PostgreSql => "pgsql",
    };
    Ok(php_array![
        "driver_name" => driver,
        "server_version" => version,
        "connection_status" => "",
    ])
}

/// Whether the database can run a query.
fn can_run(manager: &Manager, sql: &str) -> bool {
    let connection = manager.get_connection();
    let (parameters, types) = (PhpArray::new(), ParameterTypes::new());
    let query = connection.execute_query(sql, &parameters, &types);
    run_now(async { query.await.map_err(|error| from_dbal(&error)) }).is_ok()
}

/// `tableContentExists()`: whether the database has the tables of Bolt.
pub fn has_tables(manager: &Manager) -> Outcome<bool> {
    let table = manager
        .get_class_metadata(Content::CLASS)?
        .read()
        .get_table_name()?;
    Ok(can_run(manager, &format!("SELECT 1 FROM {table}")))
}

/// `hasJson()`: whether the database can read JSON.
pub fn has_json(manager: &Manager) -> bool {
    let sql = match Dialect::of(&**manager) {
        Dialect::PostgreSql => "SELECT '[1]'::json->0",
        Dialect::MySql | Dialect::Sqlite => "SELECT JSON_EXTRACT('[1]', '$[0]')",
    };
    can_run(manager, sql)
}
