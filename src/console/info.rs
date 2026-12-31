//! Port of `InfoCommand.php`, `ServerCommand.php` and `WelcomeCommand.php` in
//! `src/Command`.

use std::env::consts::OS;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;
use std::{env, fs, iter};

use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use symfony_console::command::command::Command;
use symfony_console::exception::Result;
use symfony_console::helper::question_helper::QuestionHelper;
use symfony_console::input::SuggestedValues;
use symfony_console::input::input::Input;
use symfony_console::input::input_option::{Shortcut, VALUE_OPTIONAL};
use symfony_console::output::output::OutputInterface;
use symfony_console::question::question::Question;
use symfony_console::style::symfony_style::SymfonyStyle;
use symfony_http_kernel::kernel::VERSION as SYMFONY;

use crate::console::{Context, Definition, FAILURE, SUCCESS, flag, has_flag, program};
use crate::doctrine::version::{has_json, has_tables, platform};
use crate::services::Services;
use crate::support::arr;
use crate::support::str::ucfirst;
use crate::version::{INSTALL_TYPE, VERSION};

/// The port when the option does not name one.
const PORT: u16 = 8000;

pub(super) fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            help: include_str!("help/info.txt"),
            configure: |command| {
                let description =
                    "If set, outputs whether the Database tables are initialised or not";
                flag(command, "tablesInitialised", Shortcut::None, description)
            },
            ..Definition::new(
                "Info",
                "bolt:info",
                "Info about this Bolt Installation",
                info,
            )
        },
        Definition {
            configure: configure_server,
            ..Definition::new(
                "Server",
                "bolt:server",
                "Suggest a command to run a webserver",
                server,
            )
        },
        Definition {
            help: include_str!("help/welcome.txt"),
            ..Definition::new(
                "Welcome",
                "bolt:welcome",
                "Welcome command with basic resources about Bolt.",
                welcome,
            )
        },
    ]
}

/// The line about the database.
fn database(services: &Services) -> String {
    let manager = services.manager();
    let Ok(platform) = platform(manager) else {
        return "<error>Unknown - no database connection</error>".to_owned();
    };
    let text = |name| arr::text_of(&platform, name);
    let (driver, version) = (text("driver_name"), text("server_version"));
    let missing = if has_tables(manager).unwrap_or_default() {
        ""
    } else {
        " - <error>Tables not initialised</error>"
    };
    let json = if has_json(manager) { "with" } else { "without" };
    format!("<info>{driver} {version}</info>{missing} <info>({json} JSON)</info>")
}

/// `execute()` of `InfoCommand`.
fn info(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    if has_flag(input, "tablesInitialised")? {
        let has_tables = context.with_services(|services| has_tables(services.manager()));
        return Ok(if has_tables.unwrap_or_default() {
            SUCCESS
        } else {
            FAILURE
        });
    }
    let mut style = SymfonyStyle::new(input, output)?;
    style.title("⚙️  Bolt")?;
    style.text(&[&format!("Bolt version: <comment>{VERSION}</comment>"), ""])?;
    let database = context.with_services(|services| Ok(database(services)))?;
    let release = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    style.listing(&[
        &format!("Install type: <info>{INSTALL_TYPE}</info>"),
        &format!("Database: {database}"),
        &format!("Symfony version: <info>v{SYMFONY}</info>"),
        &format!(
            "Operating System: <info>{}</info> - <comment>{}</comment>",
            ucfirst(OS),
            release.trim()
        ),
    ])?;
    style.text(&[""])?;
    Ok(SUCCESS)
}

fn configure_server(command: &mut Command) -> Result<()> {
    command
        .set_help("Suggest a command to run a webserver")
        .add_option(
            "port",
            Shortcut::One("p"),
            Some(VALUE_OPTIONAL),
            "Preferred HTTP port rather than auto-find (default is 8000-9000)",
            Value::Null,
            SuggestedValues::None,
        )?;
    let description = "Use the full path to start the server";
    flag(command, "full-path", Shortcut::None, description)
}

/// `portAvailable()`: whether no program answers at a port of this computer.
fn is_available(port: u16) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err()
}

/// `execute()` of `ServerCommand`. The program itself is the web server.
fn server(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let port = input.get_option("port")?;
    let port = if port.is_null() {
        PORT
    } else {
        u16::try_from(ops::to_int(&port)).unwrap_or(PORT)
    };
    let mut ports = iter::successors(Some(port), |port| port.checked_add(1));
    let port = ports.find(|&port| is_available(port)).unwrap_or(port);
    let folder = context.site.project_folder();
    let is_elsewhere = env::current_dir().is_ok_and(|current| current != folder);
    let folder = if is_elsewhere || has_flag(input, "full-path")? {
        format!("BOLT_PROJECT_FOLDER={} ", folder.display())
    } else {
        String::new()
    };
    let mut style = SymfonyStyle::new(input, output)?;
    style.comment(&[
        "You can <options=bold>start</> a webserver by running the following command:",
    ])?;
    style.text(&[&format!("{folder}{} 127.0.0.1:{port}", program())])?;
    Ok(SUCCESS)
}

/// `execute()` of `WelcomeCommand`.
fn welcome(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    style.title("⚙️  Bolt")?;
    style.info(&["Welcome to your new Bolt project."])?;
    for (text, address) in [
        (
            "For the full setup instructions, and other documentation, visit",
            "https://docs.bolt.cm/installation/installation",
        ),
        (
            "To ask questions and learn from our community, join our Slack channel:",
            "https://slack.bolt.cm/",
        ),
        (
            "Additional resources and tips are available at",
            "https://bolt.tips/",
        ),
    ] {
        style.text(&[&format!("{text} <href={address}>{address}</>")])?;
    }
    style.note(&[
        "If you wish to continue with SQLite, you can answer 'Y' to the next question. \
         If you'd like to use MySQL or PostgreSQL, answer 'n', configure `.env.local`, \
         and then continue the setup.",
    ])?;
    let question = "Do you want to continue the setup now? (Y/n)";
    let question = Question::confirmation(question, true, None);
    if QuestionHelper::new()
        .ask(input, style.output(), &question)?
        .is_truthy()
    {
        return context.run("bolt:setup", PhpArray::new(), output);
    }
    style.info(&[&format!(
        "To set up the database, run `{} bolt:setup` inside your new project folder.",
        program()
    )])?;
    Ok(SUCCESS)
}
