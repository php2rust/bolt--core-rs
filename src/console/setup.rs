//! Port of `src/Command/SetupCommand.php`.

use std::io::{IsTerminal as _, stdout};

use php2rs_compatibility_tools::value::php_array;
use symfony_console::command::command::Command;
use symfony_console::exception::Result;
use symfony_console::input::input::Input;
use symfony_console::input::input_option::Shortcut;
use symfony_console::output::console_output::ConsoleOutput;
use symfony_console::output::null_output::NullOutput;
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;

use crate::console::{Context, Definition, FAILURE, SUCCESS, application, flag, has_flag};
use crate::kernel::Application;

/// The commands that run first, and what the user reads when one fails.
const STEPS: [(&[&str], &str); 4] = [
    (
        &["doctrine:migrations:sync-metadata-storage"],
        "An error occurred when initialising the Doctrine Migrations metatada storage.",
    ),
    (
        &[
            "doctrine:migrations:diff",
            "--from-empty-schema",
            "--no-interaction",
        ],
        "An error occurred when creating the initial migration.",
    ),
    (
        &["doctrine:migrations:migrate", "--no-interaction"],
        "An error occurred while executing the initial migration.",
    ),
    (
        &["bolt:reset-secret"],
        "An error occurred while resetting APP_SECRET in the .env file.",
    ),
];

pub(super) fn definitions() -> Vec<Definition> {
    vec![Definition {
        configure,
        ..Definition::new(
            "Setup",
            "bolt:setup",
            "Run Bolt setup / installation commands",
            setup,
        )
    }]
}

fn configure(command: &mut Command) -> Result<()> {
    let description = "If set, no data fixtures will be created and the user will not be prompted \
                       for it. An empty database wil be initialised.";
    flag(command, "no-fixtures", Shortcut::One("nf"), description)?;
    let description = "If set, data fixtures will be created, without prompting the user for it.";
    flag(command, "fixtures", Shortcut::One("f"), description)
}

/// `Script::runConsole()`: a command with its own arguments, whose error stops
/// only that command. As in PHP, its text is visible only in a terminal.
fn run_console(site: &Application, arguments: &[&str]) -> Result<i64> {
    let mut application = application(site)?;
    application.set_auto_exit(false);
    let arguments = [&["bin/console"], arguments].concat();
    let mut input = Input::argv(&arguments, None)?;
    if stdout().is_terminal() {
        application.run(&mut input, &mut ConsoleOutput::default())
    } else {
        application.run(&mut input, &mut NullOutput::new())
    }
}

/// `execute()`.
fn setup(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut errors = Vec::new();
    let mut check = |exit_code: i64, message: &'static str| {
        if exit_code != SUCCESS {
            errors.push(message);
        }
    };
    for (arguments, message) in STEPS {
        check(run_console(context.site, arguments)?, message);
    }
    let arguments = php_array!["--developer" => true];
    let exit_code = context.run("bolt:add-user", arguments, output)?;
    check(
        exit_code,
        "An error occurred when creating the new Bolt user.",
    );
    let question = "Add fixtures (dummy content) to the Database?";
    let is_wanted = !has_flag(input, "no-fixtures")?
        && (has_flag(input, "fixtures")?
            || SymfonyStyle::new(input, output)?.confirm(question, true)?);
    if is_wanted {
        let arguments = php_array!["--append" => true];
        let exit_code = context.run("doctrine:fixtures:load", arguments, output)?;
        check(
            exit_code,
            "An error occurred while adding the fixtures (dummy content) to the database.",
        );
    }
    let mut style = SymfonyStyle::new(input, output)?;
    style.new_line(1)?;
    if !errors.is_empty() {
        style.error(&["Some errors occurred while setting up Bolt."])?;
        for error in errors {
            style.warning(&[error])?;
        }
        return Ok(FAILURE);
    }
    style.success(&[
        "Bolt was set up successfully! Start a web server, and open your Bolt site in a browser.",
    ])?;
    let arguments = php_array!["--full-path" => true];
    context.run("bolt:server", arguments, output)?;
    Ok(SUCCESS)
}
