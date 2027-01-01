//! `src/Doctrine` and `config/packages/doctrine.yaml`: opens the database of a
//! site.

use std::sync::Arc;

use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_dbal::tools::DsnParser;
use php2rs_doctrine_dbal::{Connection, DriverManager};
use php2rs_doctrine_orm::cache::pool::{ArrayAdapter, CacheItemPool};
use php2rs_doctrine_orm::configuration::Configuration;
use php2rs_doctrine_orm::entity_manager::EntityManager;
use php2rs_doctrine_orm::entity_manager_interface::EntityManagerInterface;
use php2rs_doctrine_orm::events;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::mapping::driver::AttributeDriver;
use php2rs_doctrine_orm::mapping::driver::attribute_driver::Paths;
use php2rs_doctrine_orm::mapping::naming_strategy::UnderscoreNamingStrategy;
use php2rs_doctrine_orm::tools::SchemaTool;
use php2rs_doctrine_persistence::mapping::AbstractClassMetadataFactory as _;
use php2rs_doctrine_persistence::mapping::driver::ClassNames;

pub mod dialect;
mod functions;
pub(crate) mod listeners;
pub mod registry;
mod table_prefix;
pub mod version;

use crate::doctrine::table_prefix::TablePrefix;
use crate::entity::{self, Outcome};

/// The entity manager of a site.
pub type Manager = Arc<dyn EntityManagerInterface>;

/// What the entity managers of all requests share: `doctrine.system_cache_pool`
/// of `config/packages/prod/doctrine.yaml`. The mapping and the DQL of a site
/// do not change while its program runs.
#[derive(Clone, Debug)]
pub struct Caches {
    metadata: Arc<dyn CacheItemPool>,
    queries: Arc<dyn CacheItemPool>,
}

impl Default for Caches {
    fn default() -> Self {
        Self {
            metadata: Arc::new(ArrayAdapter::new()),
            queries: Arc::new(ArrayAdapter::new()),
        }
    }
}

/// The driver for each scheme of `DATABASE_URL`, as `DoctrineBundle` has them.
const SCHEMES: [(&str, &str); 9] = [
    ("mysql", "pdo_mysql"),
    ("mysql2", "pdo_mysql"),
    ("mariadb", "pdo_mysql"),
    ("postgres", "pdo_pgsql"),
    ("postgresql", "pdo_pgsql"),
    ("pgsql", "pdo_pgsql"),
    ("sqlite", "pdo_sqlite"),
    ("sqlite3", "pdo_sqlite"),
    ("pdo-sqlite", "pdo_sqlite"),
];

/// Connects to the database of a `DATABASE_URL`.
pub fn connect(url: &str) -> Outcome<Arc<Connection>> {
    let parser = DsnParser::new(SCHEMES);
    let mut parameters = parser
        .parse(url.as_bytes())
        .map_err(|error| from_dbal(&error))?;
    if parameters.get_bytes(b"charset").is_none() {
        parameters.insert("charset", Value::from("utf8mb4"));
    }
    let connection =
        DriverManager::get_connection(parameters, None).map_err(|error| from_dbal(&error))?;
    Ok(Arc::new(connection))
}

/// Makes the entity manager for a connection. `prefix` is the start of the
/// names of the tables, such as `bolt_`, and `own` has the names of the
/// entities that are not in Bolt.
pub fn manager(
    connection: Arc<Connection>,
    prefix: &str,
    own: Vec<String>,
    caches: &Caches,
) -> Outcome<Manager> {
    entity::declare();
    let configuration = Configuration::new();
    configuration.set_metadata_cache(Arc::clone(&caches.metadata));
    configuration.set_query_cache(Arc::clone(&caches.queries));
    let classes = [entity::classes(), own].concat();
    let classes = Paths::Locator(Arc::new(ClassNames::new(classes)));
    configuration.set_metadata_driver_impl(Arc::new(AttributeDriver::new(classes, true)?));
    configuration.enable_native_lazy_objects(true)?;
    configuration.set_naming_strategy(Arc::new(UnderscoreNamingStrategy::default()));
    functions::register(&configuration);
    let manager = EntityManager::create(connection, configuration, None)?;
    let listeners = manager.get_event_manager();
    let table_prefix = Arc::new(TablePrefix::new(prefix));
    listeners.add_event_listener(&[events::LOAD_CLASS_METADATA], table_prefix);
    listeners::register(&*listeners);
    Ok(manager)
}

/// The SQL that makes the tables of all entities, as
/// `doctrine:schema:create` has it.
pub fn schema(manager: &Manager) -> Outcome<Vec<String>> {
    let classes = manager.get_metadata_factory().get_all_metadata()?;
    SchemaTool::new(manager).get_create_schema_sql(&classes)
}
