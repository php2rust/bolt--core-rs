//! The commands of the ported packages, with the names that the bundles of
//! PHP give them.

use std::sync::Arc;

use php2rs_doctrine_dbal::tools::console::command::run_sql_command::RunSqlCommand;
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
use crate::kernel::Application;
use crate::services::password_hashers;

/// The table with the versions of the database.
const VERSIONS: &str = "doctrine_migration_versions";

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
    configuration.set_schema_assets_filter(Arc::new(|name| name != VERSIONS));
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
