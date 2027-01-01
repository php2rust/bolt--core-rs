//! The commands of a site: `bin/console` of `bolt/project` with the commands
//! in `src/Command` and those of the ported packages.

use std::{env, fmt};

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_console::application::Application as ConsoleApplication;
use symfony_console::attribute::as_command::AsCommand;
use symfony_console::command::command::{Command, CommandHandler};
use symfony_console::exception::{ConsoleError, Result};
use symfony_console::input::SuggestedValues;
use symfony_console::input::input::Input;
use symfony_console::input::input_argument::{OPTIONAL, REQUIRED};
use symfony_console::input::input_option::{InputOption, Shortcut, VALUE_NONE, VALUE_REQUIRED};
use symfony_console::output::output::OutputInterface;
use symfony_http_kernel::kernel::VERSION;

use crate::entity::Outcome;
use crate::kernel::Application;
use crate::services::Services;
use crate::support::arr;

mod assets;
mod cache;
mod extensions;
mod info;
mod packages;
mod secret;
mod setup;
mod users;

/// `Command::SUCCESS`.
const SUCCESS: i64 = 0;
/// `Command::FAILURE`.
const FAILURE: i64 = 1;

/// What a command does with its input and output.
type Step<T> = fn(&mut Context<'_>, &mut Input, &mut dyn OutputInterface) -> Result<T>;

/// The site and the command that runs.
struct Context<'a> {
    site: &'a Application,
    command: &'a mut Command,
    /// The end of the text that `interact()` wrote with its style: PHP uses the
    /// same `SymfonyStyle` in `execute()`, which makes the empty lines.
    written: &'a mut Vec<u8>,
}

impl Context<'_> {
    /// Calls a function with the services of the site.
    fn with_services<T>(&self, run: impl FnOnce(&Services) -> Outcome<T>) -> Result<T> {
        let kernel = self.site.kernel().map_err(thrown)?;
        kernel.with_services(run).map_err(thrown)
    }

    /// `$this->getApplication()->find($name)->run()`.
    fn run(
        &self,
        name: &str,
        arguments: PhpArray,
        output: &mut dyn OutputInterface,
    ) -> Result<i64> {
        let Some(application) = self.command.get_application() else {
            let message = format!("The command \"{name}\" needs an application.");
            return Err(ConsoleError::Logic(message));
        };
        let command = application.application().find(name)?;
        let mut input = Input::array(arguments, None)?;
        let mut command = command.lock();
        command.run(&mut input, output)
    }
}

/// A command of Bolt: the attribute `#[AsCommand]` and the methods.
struct Definition {
    /// The name of the PHP class, without its namespace and `Command`.
    class: &'static str,
    name: &'static str,
    description: &'static str,
    help: &'static str,
    /// Adds the arguments and options.
    configure: fn(&mut Command) -> Result<()>,
    /// `interact()`: asks for what is not in the input.
    interact: Option<Step<()>>,
    /// `execute()`.
    execute: Step<i64>,
}

impl Definition {
    /// A command without arguments and options.
    const fn new(
        class: &'static str,
        name: &'static str,
        description: &'static str,
        execute: Step<i64>,
    ) -> Self {
        Self {
            class,
            name,
            description,
            help: "",
            configure: |_| Ok(()),
            interact: None,
            execute,
        }
    }
}

struct Handler {
    definition: Definition,
    class: String,
    site: Application,
    written: Vec<u8>,
}

impl Handler {
    const fn context<'a>(&'a mut self, command: &'a mut Command) -> Context<'a> {
        Context {
            site: &self.site,
            command,
            written: &mut self.written,
        }
    }
}

impl CommandHandler for Handler {
    fn class(&self) -> &str {
        &self.class
    }

    fn attribute(&self) -> Option<AsCommand> {
        let Definition {
            name, description, ..
        } = self.definition;
        Some(AsCommand::with(
            name,
            Some(description),
            &[],
            false,
            None,
            &[],
        ))
    }

    fn configure(&mut self, command: &mut Command) -> Result<()> {
        command.set_help(self.definition.help);
        (self.definition.configure)(command)
    }

    fn interact(
        &mut self,
        command: &mut Command,
        input: &mut Input,
        output: &mut dyn OutputInterface,
    ) -> Result<()> {
        let Some(interact) = self.definition.interact else {
            return Ok(());
        };
        interact(&mut self.context(command), input, output)
    }

    fn execute(
        &mut self,
        command: &mut Command,
        input: &mut Input,
        output: &mut dyn OutputInterface,
    ) -> Result<i64> {
        let execute = self.definition.execute;
        execute(&mut self.context(command), input, output)
    }
}

/// An error of the site as the console takes it.
const fn thrown(error: Thrown) -> ConsoleError {
    ConsoleError::Thrown(error)
}

/// The name of this program, as the user wrote it.
fn program() -> String {
    env::args().next().unwrap_or_default()
}

/// Adds an argument that can be absent.
fn optional_argument(command: &mut Command, name: &str, description: &str) -> Result<()> {
    argument(command, name, OPTIONAL, description)
}

/// Adds an argument that must be there.
fn required_argument(command: &mut Command, name: &str, description: &str) -> Result<()> {
    argument(command, name, REQUIRED, description)
}

fn argument(command: &mut Command, name: &str, mode: i64, description: &str) -> Result<()> {
    let suggested = SuggestedValues::None;
    command.add_argument(name, Some(mode), description, Value::Null, suggested)?;
    Ok(())
}

/// Adds an option without a value.
fn flag(command: &mut Command, name: &str, shortcut: Shortcut, description: &str) -> Result<()> {
    let (mode, suggested) = (Some(VALUE_NONE), SuggestedValues::None);
    command.add_option(name, shortcut, mode, description, Value::Null, suggested)?;
    Ok(())
}

/// The text of an argument, `None` when it is absent.
fn text_argument(input: &Input, name: &str) -> Result<Option<String>> {
    let value = input.get_argument(name)?;
    Ok((!value.is_null()).then(|| arr::text(&value)))
}

/// Whether the input has an option without a value.
fn has_flag(input: &Input, name: &str) -> Result<bool> {
    input.get_option(name).map(|value| value.is_truthy())
}

/// The program with all commands of a site.
pub fn application(site: &Application) -> Result<ConsoleApplication> {
    let mut application = ConsoleApplication::new("Symfony", VERSION);
    let environment = site.variable("APP_ENV");
    application.with_definition(|definition| {
        let options = [
            (
                "env",
                Shortcut::One("e"),
                VALUE_REQUIRED,
                "The Environment name.",
                environment.as_str().into(),
            ),
            (
                "no-debug",
                Shortcut::None,
                VALUE_NONE,
                "Switch off debug mode.",
                Value::Null,
            ),
        ];
        for (name, shortcut, mode, description, default) in options {
            let suggested = SuggestedValues::None;
            definition.add_option(InputOption::new(
                name,
                shortcut,
                Some(mode),
                description,
                default,
                suggested,
            )?)?;
        }
        Ok(())
    })?;
    let definitions = [
        assets::definitions(),
        cache::definitions(),
        extensions::definitions(),
        info::definitions(),
        secret::definitions(),
        setup::definitions(),
        users::definitions(),
    ];
    for definition in definitions.into_iter().flatten() {
        let handler = Handler {
            class: format!("Bolt\\Command\\{}Command", definition.class),
            site: site.clone(),
            written: Vec::new(),
            definition,
        };
        application.add_command(Command::with_handler(handler, None)?)?;
    }
    packages::add(&mut application, site)?;
    for command in site.commands()? {
        application.add_command(command)?;
    }
    Ok(application)
}

/// Runs the command that the arguments of the process name, and gives the exit
/// code.
pub fn run(site: &Application) -> Result<i64> {
    let mut application = application(site)?;
    application.set_auto_exit(false);
    application.run_default()
}

impl fmt::Debug for Handler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handler")
            .field("name", &self.definition.name)
            .finish_non_exhaustive()
    }
}
