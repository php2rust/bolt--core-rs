//! The commands of the ported packages, with the names that the bundles of
//! PHP give them.

use std::sync::Arc;

use doctrine_fixtures::command::load;
use doctrine_migrations::{Configuration, Migrations, SchemaFuture, SchemaProvider, command};
use php2rs_doctrine_dbal::tools::console::command::run_sql_command::RunSqlCommand;
use php2rs_doctrine_orm::entity_manager_interface::EntityManagerInterface;
use php2rs_doctrine_orm::tools::console::command::info_command::InfoCommand;
use php2rs_doctrine_orm::tools::console::command::mapping_describe_command::MappingDescribeCommand;
use php2rs_doctrine_orm::tools::console::command::run_dql_command::RunDqlCommand;
use php2rs_doctrine_orm::tools::console::command::schema_tool::create_command::CreateCommand;
use php2rs_doctrine_orm::tools::console::command::schema_tool::drop_command::DropCommand;
use php2rs_doctrine_orm::tools::console::command::schema_tool::update_command::UpdateCommand;
use php2rs_doctrine_orm::tools::console::command::validate_schema_command::ValidateSchemaCommand;
use php2rs_doctrine_orm::tools::console::connection_from_manager_provider::ConnectionFromManagerProvider;
use php2rs_doctrine_orm::tools::console::entity_manager_provider::{
    EntityManagerProvider, SingleManagerProvider,
};
use php2rs_doctrine_orm::tools::schema_tool::SchemaTool;
use php2rs_doctrine_persistence::mapping::AbstractClassMetadataFactory as _;
use symfony_console::application::Application as ConsoleApplication;
use symfony_console::command::command::Command;
use symfony_console::exception::Result;
use symfony_mailer::command::mailer_test_command::MailerTestCommand;
use symfony_mailer::transport_factory::Transport;
use symfony_password_hasher::command::user_password_hash_command::UserPasswordHashCommand;
use symfony_translation::command::xliff_lint_command::XliffLintCommand;
use symfony_yaml::Environment;
use symfony_yaml::command::lint_command::LintCommand;

use crate::console::thrown;
use crate::entity::{Entity, User};
use crate::fixtures::Fixtures;
use crate::kernel::Application;
use crate::services::password_hashers;

/// The namespace of `config/packages/doctrine_migrations.yaml`, which is the
/// start of the name of each version.
const NAMESPACE: &str = "DoctrineMigrations";
/// The folder with the migrations in the folder of the project.
const FOLDER: &str = "migrations";

/// `OrmSchemaProvider`: the tables of the entities, in the order of their names.
fn entity_schema(manager: Arc<dyn EntityManagerInterface>) -> SchemaFuture {
    Box::pin(async move {
        let mut classes = manager.get_metadata_factory().get_all_metadata()?;
        classes.sort_by_key(|class| class.read().get_table_name().unwrap_or_default());
        let tool = SchemaTool::new(&manager);
        tool.get_schema_from_metadata_async(&classes).await
    })
}

/// The commands `doctrine:migrations:*`.
fn migrations(
    site: &Application,
    manager: &Arc<dyn EntityManagerInterface>,
) -> Result<Vec<Command>> {
    let folder = site.project_folder().join(FOLDER);
    let configuration = Configuration::new(NAMESPACE, folder);
    let connection = Arc::clone(manager.get_connection());
    let manager = Arc::clone(manager);
    let schema: SchemaProvider = Arc::new(move || entity_schema(Arc::clone(&manager)));
    command::all(&Migrations::new(connection, configuration, schema))
}

/// Adds the commands. Those that need a connection to the database or to a
/// mail server make it when they run.
pub(super) fn add(application: &mut ConsoleApplication, site: &Application) -> Result<()> {
    let manager = site.manager().map_err(thrown)?;
    let managers: Arc<dyn EntityManagerProvider> =
        Arc::new(SingleManagerProvider::new(Arc::clone(&*manager)));
    let connections = Arc::new(ConnectionFromManagerProvider::new(Arc::clone(&managers)));
    let provider = || Arc::clone(&managers);
    // `SchemaFilterListener` of the bundle for migrations: these two commands
    // do not see the table with the versions.
    let manager = site.manager().map_err(thrown)?;
    let configuration = manager.get_connection().get_configuration();
    let versions = Configuration::new(NAMESPACE, FOLDER).table;
    configuration.set_schema_assets_filter(Arc::new(move |name| name != versions));
    let filtered: Arc<dyn EntityManagerProvider> =
        Arc::new(SingleManagerProvider::new(Arc::clone(&*manager)));
    for (name, command) in [
        ("dbal:run-sql", RunSqlCommand::command(connections)?),
        ("doctrine:mapping:info", InfoCommand::command(provider())?),
        (
            "doctrine:mapping:describe",
            MappingDescribeCommand::command(provider())?,
        ),
        ("doctrine:query:dql", RunDqlCommand::command(provider())?),
        (
            "doctrine:schema:create",
            CreateCommand::command(provider())?,
        ),
        ("doctrine:schema:drop", DropCommand::command(provider())?),
        (
            "doctrine:schema:update",
            UpdateCommand::command(Arc::clone(&filtered))?,
        ),
        (
            "doctrine:schema:validate",
            ValidateSchemaCommand::command(filtered)?,
        ),
    ] {
        add_named(application, name, command)?;
    }
    for command in migrations(site, &*site.manager().map_err(thrown)?)? {
        application.add_command(command)?;
    }
    let fixtures = Fixtures(site.clone());
    application.add_command(load(Box::new(fixtures))?)?;
    let hashers = Arc::new(password_hashers());
    let hash = UserPasswordHashCommand::new(hashers, vec![User::CLASS.to_owned()]);
    let environment = Arc::new(Environment::default());
    for command in [
        hash.command()?,
        LintCommand::command(None, environment, None, None)?,
        XliffLintCommand::command(None, None, None, true)?,
    ] {
        application.add_command(command)?;
    }
    // A site without a correct `MAILER_DSN` has all other commands.
    if let Ok(transport) = Transport::from_dsn(&site.mailer(), None, None) {
        application.add_command(MailerTestCommand::command(transport)?)?;
    }
    Ok(())
}

fn add_named(application: &mut ConsoleApplication, name: &str, mut command: Command) -> Result<()> {
    command.set_name(name)?;
    application.add_command(command)?;
    Ok(())
}
