//! Port of `src/Command/LoadDataFixturesDoctrineCommand.php` of the bundle,
//! `doctrine:fixtures:load`.

use std::fmt;

use php2rs_compatibility_tools::value::Value;
use symfony_console::attribute::as_command::AsCommand;
use symfony_console::command::command::{Command, CommandHandler};
use symfony_console::exception::{ConsoleError, Result};
use symfony_console::input::SuggestedValues;
use symfony_console::input::input::Input;
use symfony_console::input::input_option::{Shortcut, VALUE_IS_ARRAY, VALUE_NONE, VALUE_REQUIRED};
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;

use crate::executor::{Executor, Mode};
use crate::purger::Purger;
use crate::{Fixture, Manager, Source, loader};

struct Handler {
    source: Box<dyn Source>,
}

impl fmt::Debug for Handler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handler").finish_non_exhaustive()
    }
}

/// The command for the fixtures of an application.
pub fn load(source: Box<dyn Source>) -> Result<Command> {
    Command::with_handler(Handler { source }, None)
}

fn has(input: &Input, name: &str) -> Result<bool> {
    Ok(input.get_option(name)?.is_truthy())
}

/// The values of an option that can be there many times.
fn list(input: &Input, name: &str) -> Result<Vec<String>> {
    let values = input.get_option(name)?;
    let values = values.as_array().map(|values| {
        let texts = values.values().filter_map(Value::to_php_string);
        texts
            .map(|text| text.to_string_lossy().into_owned())
            .collect()
    });
    Ok(values.unwrap_or_default())
}

impl Handler {
    fn load(&self, input: &Input, style: &mut SymfonyStyle<'_>) -> Result<i64> {
        let groups = list(input, "group")?;
        let mode = if has(input, "append")? {
            Mode::Append
        } else {
            Mode::Replace
        };
        let is_dry_run = has(input, "dry-run")?;
        let purger = Purger {
            excluded: list(input, "purge-exclusions")?,
            truncate: has(input, "purge-with-truncate")?,
        };
        let mut exit_code = 0;
        let mut act = |manager: &Manager, fixtures: &[&dyn Fixture]| {
            let fixtures = loader::select(fixtures, &groups)?;
            let thrown = ConsoleError::into_thrown;
            if fixtures.is_empty() {
                let mut message = "Could not find any fixture services to load".to_owned();
                if !groups.is_empty() {
                    message.extend([" in the groups (", &groups.join(", "), ")"]);
                }
                exit_code = 1;
                return style.error(&[&format!("{message}.")]).map_err(thrown);
            }
            if is_dry_run {
                style
                    .text(&["  <comment>(dry-run)</comment>"])
                    .map_err(thrown)?;
            }
            let mut log = |message: &str| {
                let line = format!("  <comment>></comment> <info>{message}</info>");
                style.text(&[&line]).map_err(thrown)
            };
            let mut executor = Executor {
                manager,
                purger: purger.clone(),
                mode,
                is_dry_run,
                log: &mut log,
            };
            executor.execute(&fixtures)
        };
        self.source.run(&mut act).map_err(ConsoleError::Thrown)?;
        Ok(exit_code)
    }
}

impl CommandHandler for Handler {
    fn class(&self) -> &'static str {
        "Doctrine\\Bundle\\FixturesBundle\\Command\\LoadDataFixturesDoctrineCommand"
    }

    fn attribute(&self) -> Option<AsCommand> {
        let description = Some("Load data fixtures to your database");
        let name = "doctrine:fixtures:load";
        Some(AsCommand::with(name, description, &[], false, None, &[]))
    }

    fn configure(&mut self, command: &mut Command) -> Result<()> {
        command.set_help(include_str!("help/load.txt"));
        let many = VALUE_IS_ARRAY | VALUE_REQUIRED;
        for (name, mode, description) in [
            (
                "append",
                VALUE_NONE,
                "Append the data fixtures instead of deleting all data from the database first.",
            ),
            ("dry-run", VALUE_NONE, "Load the fixtures as a dry run."),
            (
                "group",
                many,
                "Only load fixtures that belong to this group",
            ),
            (
                "purge-exclusions",
                many,
                "List of database tables to ignore while purging",
            ),
            (
                "purge-with-truncate",
                VALUE_NONE,
                "Purge data by using a database-level TRUNCATE statement",
            ),
        ] {
            let (shortcut, suggested) = (Shortcut::None, SuggestedValues::None);
            let mode = Some(mode);
            command.add_option(name, shortcut, mode, description, Value::Null, suggested)?;
        }
        Ok(())
    }

    fn execute(
        &mut self,
        _command: &mut Command,
        input: &mut Input,
        output: &mut dyn OutputInterface,
    ) -> Result<i64> {
        let mut style = SymfonyStyle::new(input, output)?;
        if !has(input, "dry-run")? && !has(input, "append")? {
            let database = self.source.database().map_err(ConsoleError::Thrown)?;
            let question = format!(
                "Careful, database \"{database}\" will be purged. Do you want to continue?"
            );
            if !style.confirm(&question, !input.is_interactive())? {
                return Ok(0);
            }
        }
        self.load(input, &mut style)
    }
}
