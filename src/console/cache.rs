//! Port of `ClearListFormatCommand.php`, `UpdateListFormatCommand.php` and
//! `ClearThumbnailCacheCommand.php` in `src/Command`, and of `cache:clear`.

use std::path::Path;

use symfony_console::exception::Result;
use symfony_console::input::input::Input;
use symfony_console::input::input_option::Shortcut;
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;

use crate::cache;
use crate::console::{Context, Definition, SUCCESS, flag, thrown};
use crate::files::failed;
use crate::repository::content;

/// The number of records that one call of `bolt:update-list-format` changes.
const AMOUNT: i64 = 10_000;

pub(super) fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            help: include_str!("help/list_format_clear.txt"),
            ..Definition::new(
                "ClearListFormat",
                "cache:list-format-clear",
                "Clear Bolt's cached ListFormat data. ",
                clear_formats,
            )
        },
        Definition {
            help: include_str!("help/update_list_format.txt"),
            ..Definition::new(
                "UpdateListFormat",
                "bolt:update-list-format",
                "Update Bolt's cached ListFormat data. ",
                update_formats,
            )
        },
        Definition {
            help: include_str!("help/thumbs.txt"),
            ..Definition::new(
                "ClearThumbnailCache",
                "cache:thumbs",
                "Clear Bolt's thumbnail cache folder",
                clear_thumbnails,
            )
        },
        Definition {
            // There is nothing to warm up, but scripts can have the options.
            configure: |command| {
                let description = "Do not warm up the cache";
                flag(command, "no-warmup", Shortcut::None, description)?;
                let description = "Skip optional cache warmers (faster)";
                flag(command, "no-optional-warmers", Shortcut::None, description)
            },
            help: include_str!("help/cache_clear.txt"),
            ..Definition::new("CacheClear", "cache:clear", "Clear the cache", clear)
        },
    ]
}

/// `ClearListFormatCommand`.
fn clear_formats(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    style.text(&["// Clearing the Bolt Content `list_format` and `title` columns."])?;
    context.with_services(|services| content::clear_formats(services.manager()))?;
    style.success(&["Cleared successfully. Be sure to run `bolt:update-list-format` next."])?;
    Ok(SUCCESS)
}

/// `UpdateListFormatCommand`.
fn update_formats(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    SymfonyStyle::new(input, output)?
        .text(&["// Updating the Bolt Content `list_format` and `title` columns."])?;
    let count =
        context.with_services(|services| content::count_without_format(services.manager()))?;
    output.write(&format!("{count} records to go"))?;
    let steps =
        context.with_services(|services| content::update_formats(services.manager(), AMOUNT))?;
    output.write(&".".repeat(steps))?;
    SymfonyStyle::new(input, output)?.success(&["Rows updated successfully."])?;
    Ok(SUCCESS)
}

/// `ClearThumbnailCacheCommand`.
fn clear_thumbnails(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    style.text(&["// Clearing the Bolt thumbnail cache folder"])?;
    let folder = context
        .with_services(|services| Ok(services.shared().config.paths().resolve("thumbs")?))?;
    if cache::clear_thumbnails(Path::new(&folder)) {
        style.success(&["Thumbnail cache folder cleared successfully."])?;
    } else {
        style.warning(&[
            "Not all files in the Thumbnail cache could be cleared successfully. \
             Remove them manually",
        ])?;
    }
    Ok(SUCCESS)
}

/// `cache:clear`.
fn clear(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    style.comment(&[
        "Clearing the cache for the <info>prod</info> environment with debug <info>false</info>",
    ])?;
    cache::clear(&context.site.cache_folder()).map_err(|error| thrown(failed(&error)))?;
    style
        .success(&["Cache for the \"prod\" environment (debug=false) was successfully cleared."])?;
    Ok(SUCCESS)
}
