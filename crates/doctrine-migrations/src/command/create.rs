//! Port of `DiffCommand.php`, `GenerateCommand.php` and
//! `DumpSchemaCommand.php`: the commands that make a new file.

use symfony_console::command::command::Command;
use symfony_console::exception::{ConsoleError, Result};
use symfony_console::input::input::Input;
use symfony_console::input::input_option::{VALUE_IS_ARRAY, VALUE_REQUIRED};
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;

use super::{CANCELLED, Definition, SUCCESS, can_execute, flag, has, option, text, wait};
use crate::Migrations;
use crate::exception::{is_no_changes, no_dump};
use crate::generator::{Change, Tables, difference, dump as dump_tables, version, write};
use crate::plan::State;

pub(super) fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            name: "diff",
            description: "Generate a migration by comparing your current database to your \
                          mapping information.",
            help: include_str!("help/diff.txt"),
            configure: configure_diff,
            execute: diff,
        },
        Definition {
            name: "generate",
            description: "Generate a blank migration class.",
            help: include_str!("help/generate.txt"),
            configure: |_| Ok(()),
            execute: generate,
        },
        Definition {
            name: "dump-schema",
            description: "Dump the schema for your database to a migration.",
            help: include_str!("help/dump_schema.txt"),
            configure: |command| {
                let mode = VALUE_REQUIRED | VALUE_IS_ARRAY;
                let description = "Filter the tables to dump via Regex.";
                option(command, "filter-tables", mode, description)
            },
            execute: dump,
        },
    ]
}

fn configure_diff(command: &mut Command) -> Result<()> {
    let description = "Tables which are filtered by Regular Expression.";
    option(command, "filter-expression", VALUE_REQUIRED, description)?;
    let description = "Do not throw an exception when no changes are detected.";
    flag(command, "allow-empty-diff", description)?;
    let description = "Generate a full migration as if the current database was empty.";
    flag(command, "from-empty-schema", description)
}

/// Writes the file, and shows how to run it. The commands use different
/// characters around the version.
fn finish(
    migrations: &Migrations,
    style: &mut SymfonyStyle<'_>,
    change: &Change,
    [start, quote, end]: [&str; 3],
) -> Result<()> {
    let version = version(migrations);
    let path = write(migrations, &version, change).map_err(ConsoleError::Thrown)?;
    let version = if quote == "\"" {
        version.replace('\\', "\\\\")
    } else {
        version
    };
    let mut lines = vec![
        format!("{start} \"<info>{}</info>\"", path.display()),
        String::new(),
        format!(
            "To run just this migration for testing purposes, you can use \
             <info>migrations:execute --up {quote}{version}{quote}</info>"
        ),
        String::new(),
        format!(
            "To revert the migration you can use \
             <info>migrations:execute --down {quote}{version}{quote}</info>"
        ),
        String::new(),
    ];
    if !end.is_empty() {
        lines.extend([end.to_owned(), String::new()]);
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    style.text(&lines)
}

/// `checkNewMigrationsOrExecutedUnavailable()`: whether to continue.
fn accepts(style: &mut SymfonyStyle<'_>, state: &State) -> Result<bool> {
    let (new, unavailable) = (state.new_migrations().len(), state.unavailable().len());
    if new == 0 && unavailable == 0 {
        return Ok(true);
    }
    if new != 0 {
        style.warning(&[&format!("You have {new} available migrations to execute.")])?;
    }
    if unavailable != 0 {
        style.warning(&[&format!(
            "You have {unavailable} previously executed migrations in the database that are not \
             registered migrations."
        )])?;
    }
    can_execute(style, "Are you sure you wish to continue?")
}

/// `DiffCommand`.
fn diff(
    migrations: &Migrations,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    let tables = Tables {
        only: text(&input.get_option("filter-expression")?),
        from_empty: has(input, "from-empty-schema")?,
    };
    let state = wait(State::read(migrations))?;
    if !accepts(&mut style, &state)? {
        style.error(&["Migration cancelled!"])?;
        return Ok(CANCELLED);
    }
    let change = match wait(difference(migrations, &tables)) {
        Err(ConsoleError::Thrown(error))
            if is_no_changes(&error) && has(input, "allow-empty-diff")? =>
        {
            style.error(&[&error.message.to_string_lossy()])?;
            return Ok(SUCCESS);
        }
        change => change?,
    };
    let start = "Generated new migration class to";
    finish(migrations, &mut style, &change, [start, "\"", ""])?;
    Ok(SUCCESS)
}

/// `GenerateCommand`.
fn generate(
    migrations: &Migrations,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    let start = "Generated new migration class to";
    let change = Change::default();
    finish(migrations, &mut style, &change, [start, "'", ""])?;
    Ok(SUCCESS)
}

/// `DumpSchemaCommand`.
fn dump(
    migrations: &Migrations,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    let without = input.get_option("filter-tables")?;
    let without: Vec<String> = without
        .as_array()
        .map(|without| without.values().filter_map(text).collect())
        .unwrap_or_default();
    if !wait(State::read(migrations))?.available.is_empty() {
        let namespace = &migrations.configuration.namespace;
        return Err(ConsoleError::Thrown(no_dump(namespace)));
    }
    let change = wait(dump_tables(migrations, &without))?;
    let start = "Dumped your schema to a new migration class at";
    let end = "To use this as a rollup migration you can use the <info>migrations:rollup</info> \
               command.";
    finish(migrations, &mut style, &change, [start, "\"", end])?;
    Ok(SUCCESS)
}
