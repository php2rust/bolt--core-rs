//! Port of `ExtensionsConfigureCommand.php`, `ExtensionsListCommand.php` and
//! `ExtensionsShowCommand.php` in `src/Command`.

use symfony_console::command::command::Command;
use symfony_console::exception::Result;
use symfony_console::helper::table::Row;
use symfony_console::helper::table_cell::Cell;
use symfony_console::input::input::Input;
use symfony_console::input::input_option::Shortcut;
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;

use crate::console::{
    Context, Definition, FAILURE, SUCCESS, flag, has_flag, required_argument, text_argument, thrown,
};

pub(super) fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            configure,
            ..Definition::new(
                "ExtensionsConfigure",
                "extensions:configure",
                "Copy the config/config.yaml and asset files from extensions.",
                make_files,
            )
        },
        Definition::new(
            "ExtensionsList",
            "extensions:list",
            "List installed Extensions",
            list,
        ),
        Definition {
            configure: |command| required_argument(command, "name", "Extension name"),
            ..Definition::new(
                "ExtensionsShow",
                "extensions:show",
                "Show details for an extension",
                show,
            )
        },
    ]
}

fn configure(command: &mut Command) -> Result<()> {
    let description = "If set, Bolt will copy the default extension config.yaml file";
    flag(command, "with-config", Shortcut::None, description)
}

/// `ExtensionsConfigureCommand`: the routes and services of an extension are a
/// part of the program, so only the files with its settings are left.
fn make_files(
    context: &mut Context<'_>,
    input: &mut Input,
    _output: &mut dyn OutputInterface,
) -> Result<i64> {
    if has_flag(input, "with-config")? {
        let extensions = context.site.extensions();
        context.with_services(|services| {
            // The first call for the settings makes the file.
            let config = &services.shared().config;
            extensions
                .iter()
                .try_for_each(|extension| extension.config(config).map(|_| ()))
        })?;
    }
    for extension in context.site.extensions() {
        if let Some(install) = extension.install {
            install(context.site).map_err(thrown)?;
        }
    }
    Ok(SUCCESS)
}

/// `ExtensionsListCommand`.
fn list(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let rows = context.site.extensions().iter().map(|extension| {
        let package = extension.package.as_ref();
        let package = package.map_or("No Package", |package| package.name.as_str());
        Row::cells([package, &extension.class, &extension.name])
    });
    let rows: Vec<Row> = rows.collect();
    let mut style = SymfonyStyle::new(input, output)?;
    if rows.is_empty() {
        style.caution(&["No installed extensions could be found"])?;
    } else {
        style.text(&["Currently installed extensions:"])?;
        let headers = ["Package name", "Class", "Extension name"];
        style.table(headers.map(Cell::from).into(), rows)?;
    }
    Ok(SUCCESS)
}

/// `ExtensionsShowCommand`: `name` is the class of the extension.
fn show(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let name = text_argument(input, "name")?.unwrap_or_default();
    let mut style = SymfonyStyle::new(input, output)?;
    let mut extensions = context.site.extensions().iter();
    let Some(extension) = extensions.find(|extension| extension.class == name) else {
        style.caution(&["No such extension."])?;
        return Ok(FAILURE);
    };
    style.text(&["Details for:"])?;
    let row = Row::cells([extension.class.as_str(), &extension.name]);
    style.table(
        ["Class", "Extension name"].map(Cell::from).into(),
        vec![row],
    )?;
    style.text(&["Dependencies:"])?;
    let package = extension.package.as_ref();
    let dependencies = package.map_or(&[][..], |package| &package.dependencies);
    if dependencies.is_empty() {
        style.text(&["No known dependencies"])?;
    } else {
        let rows = dependencies.iter();
        let rows = rows.map(|(name, version)| Row::cells([name.as_str(), version]));
        let headers = ["Dependency", "Version"].map(Cell::from);
        style.table(headers.into(), rows.collect())?;
    }
    Ok(SUCCESS)
}
