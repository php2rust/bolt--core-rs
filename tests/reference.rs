//! The reference site: its configuration, and its database in the memory of
//! the process (`scripts/record/database.php`).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use bolt::configuration::Config;
use bolt::configuration::content::content_type;
use bolt::doctrine::{self, Caches, Manager};
use bolt::site::{self, Guard, Site};
use bolt::support::arr;
use php2rs_compatibility_tools::value::{PhpArray, Value, json};
use php2rs_doctrine_dbal::ParameterTypes;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;

use crate::configuration::options;

/// The host in the recorded values: PHP has none without a real request.
const HOST: &str = "http://:";

/// A file of `tests/data`.
pub fn recorded(name: &str) -> PhpArray {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{name}.json"));
    let value = json::decode_assoc(&fs::read(path).unwrap(), 512, false).unwrap();
    value.as_array().unwrap().clone()
}

/// The rows of the tables, without the foreign key checks of the inserts.
fn fill(manager: &Manager) {
    let connection = manager.get_connection();
    let (none, types) = (PhpArray::new(), ParameterTypes::new());
    let run = |sql: &str| {
        let run = connection.execute_statement(sql, &none, &types);
        run_now(async { run.await.map_err(|error| from_dbal(&error)) }).unwrap();
    };
    run("PRAGMA foreign_keys = OFF");
    for sql in doctrine::schema(manager).unwrap() {
        run(&sql);
    }
    run("BEGIN");
    for (table, rows) in &recorded("database/rows") {
        for row in rows.as_array().unwrap().values() {
            let table = arr::key_text(table);
            let insert = connection.insert(&table, row.as_array().unwrap(), &types);
            run_now(async { insert.await.map_err(|error| from_dbal(&error)) }).unwrap();
        }
    }
    run("COMMIT");
}

/// The entity manager of a new database with the rows of the site.
pub fn manager() -> Manager {
    let connection = doctrine::connect("sqlite:///:memory:").unwrap();
    let manager = doctrine::manager(connection, "bolt_", Vec::new(), &Caches::default()).unwrap();
    fill(&manager);
    manager
}

/// The site in a language, with its database.
pub struct Reference {
    /// The entity manager.
    pub manager: Manager,
    _site: Guard,
}

impl Reference {
    /// Makes the database and makes the site the current one of the thread.
    pub fn new(locale: &str) -> Self {
        Self::with_configuration("project", locale)
    }

    /// The same with the configuration of another folder in `tests/sites`.
    pub fn with_configuration(site: &str, locale: &str) -> Self {
        let config = Arc::new(Config::load(&options(site)).unwrap());
        let site = Site::new(config, "en", HOST).with_locale(locale).enter();
        Self {
            manager: manager(),
            _site: site,
        }
    }

    /// The definition of a content type.
    pub fn content_type(name: &str) -> PhpArray {
        content_type(name, &site::current().unwrap().section("contenttypes"))
    }
}

/// A value as JSON text, to compare it with a recorded one.
pub fn to_json(value: impl Into<Value>) -> String {
    let flags =
        json::JSON_UNESCAPED_UNICODE | json::JSON_UNESCAPED_SLASHES | json::JSON_PRETTY_PRINT;
    let encoded = json::encode(&value.into(), flags, 512).unwrap();
    format!("{}\n", encoded.json.unwrap())
}
