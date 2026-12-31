//! Port of `CopyAssetsCommand.php` and `CopyThemesCommand.php` in
//! `src/Command`: copies the public files of the packages `bolt/assets` and
//! `bolt/themes`, which are in the folder `vendor` of the site.

use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::value::{Thrown, ops};
use serde::Deserialize;
use symfony_console::exception::Result;
use symfony_console::helper::table::Row;
use symfony_console::helper::table_cell::Cell;
use symfony_console::input::input::Input;
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;
use symfony_filesystem::{Class, Error, Filesystem, MirrorOptions};
use symfony_finder::finder::Finder;

use crate::console::{
    Context, Definition, FAILURE, SUCCESS, optional_argument, text_argument, thrown,
};
use crate::entity::Outcome;

/// The permissions of a new folder, when the configuration has none.
const FOLDER_MODE: i64 = 0o775;
/// The themes of `bolt/themes`.
const THEMES: [&str; 3] = ["base-2021", "base-2018", "skeleton"];

pub(super) fn definitions() -> Vec<Definition> {
    vec![
        Definition::new(
            "CopyAssets",
            "bolt:copy-assets",
            "Copy built asset files into the project root",
            copy_assets,
        ),
        Definition {
            configure: |command| {
                let description = "Specify the theme that needs to be copied.";
                optional_argument(command, "theme", description)
            },
            ..Definition::new(
                "CopyThemes",
                "bolt:copy-themes",
                "Copy theme files into the public/themes folder",
                copy_themes,
            )
        },
    ]
}

/// `hardCopy()`: replaces a folder with a copy of another one.
fn copy(from: &Path, to: &Path, mode: u32) -> std::result::Result<(), Error> {
    let (from, to) = (from.to_string_lossy(), to.to_string_lossy());
    let (from, to) = (from.as_bytes(), to.as_bytes());
    Filesystem.remove(&[to])?;
    Filesystem.mkdir(to, mode)?;
    let mut finder = Finder::create();
    finder.ignore_dot_files(false);
    let files = finder.r#in(from).and_then(|finder| finder.get_iterator());
    let files = files.map_err(|error| Error::new(Class::Io, error.to_string()))?;
    let mut files = files.map(|file| {
        file.map(|file| file.get_pathname().to_vec())
            .map_err(|error| Error::new(Class::Io, error.to_string()))
    });
    Filesystem.mirror(from, to, Some(&mut files), MirrorOptions::default())
}

/// `vendor/composer/installed.json`.
#[derive(Deserialize)]
struct Installed {
    packages: Vec<InstalledPackage>,
}

#[derive(Deserialize)]
struct InstalledPackage {
    name: String,
    #[serde(rename = "type", default)]
    kind: String,
}

/// The kind of folders that a command copies.
struct Kind {
    /// The start of the first line.
    title: &'static str,
    /// The title of the column with the names.
    column: &'static str,
    /// The messages at the end.
    success: &'static str,
    failure: &'static str,
}

/// Copies folders of `vendor/bolt` to the public folder, and shows a table
/// with the results.
fn install(
    context: &Context<'_>,
    kind: &Kind,
    folders: &[(String, String)],
    input: &Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    style.new_line(1)?;
    style.text(&[&format!(
        "Installing Bolt {} as <info>hard copies</info>.",
        kind.title
    )])?;
    style.new_line(1)?;
    let mode = context.with_services(|services| {
        let mode = services
            .shared()
            .config
            .get("general/filepermissions/folders");
        Ok(mode.map_or(FOLDER_MODE, |mode| ops::to_int(&mode)))
    })?;
    let mode = u32::try_from(mode).unwrap_or_default();
    let source = context.site.project_folder().join("vendor");
    let target = context.site.public_folder();
    let mut exit_code = SUCCESS;
    let mut rows = Vec::new();
    for (from, to) in folders {
        let name = to.rsplit('/').next().unwrap_or(to);
        let (mark, message) = match copy(&source.join(from), &target.join(to), mode) {
            Ok(()) => ("<fg=green;options=bold>✔</>", "copied".to_owned()),
            Err(error) => {
                exit_code = FAILURE;
                ("<fg=red;options=bold>✘</>", error.to_string())
            }
        };
        rows.push(Row::cells([mark, name, &message]));
    }
    if !rows.is_empty() {
        let headers = ["", kind.column, "Method / Error"].map(Cell::from);
        style.table(headers.into(), rows)?;
    }
    if folders.is_empty() {
        style.success(&["No themes were provided by any bundle."])?;
    } else if exit_code == SUCCESS {
        style.success(&[kind.success])?;
    } else {
        style.error(&[kind.failure])?;
    }
    Ok(exit_code)
}

/// `CopyAssetsCommand`.
fn copy_assets(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let kind = Kind {
        title: "assets",
        column: "Folder",
        success: "All assets were successfully installed.",
        failure: "Some errors occurred while installing assets.",
    };
    let folders = [("bolt/assets/assets".to_owned(), "assets".to_owned())];
    install(context, &kind, &folders, input, output)
}

/// `getThemes()`: the packages of the type `bolt-theme` that Composer has
/// installed, without `bolt/themes`.
fn theme_packages(project: &Path) -> Outcome<Vec<String>> {
    let Ok(installed) = fs::read(project.join("vendor/composer/installed.json")) else {
        return Ok(Vec::new());
    };
    let installed: Installed = serde_json::from_slice(&installed)
        .map_err(|error| Thrown::new("JsonException", error.to_string(), 0))?;
    let packages = installed.packages.into_iter();
    let themes = packages.filter(|package| package.kind == "bolt-theme");
    let names = themes.map(|package| package.name);
    Ok(names.filter(|name| name != "bolt/themes").collect())
}

/// `CopyThemesCommand`. The templates of a theme are a part of the program;
/// this is for the other files of the theme.
fn copy_themes(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let kind = Kind {
        title: "themes",
        column: "Theme",
        success: "All themes were successfully installed.",
        failure: "Some errors occurred while installing themes.",
    };
    let project = context.site.project_folder();
    let mut folders = Vec::new();
    if project.join("vendor/bolt/themes").exists() {
        let themes = THEMES.map(|theme| format!("bolt/themes/{theme}"));
        folders
            .extend(themes.map(|theme| (theme.clone(), theme.replacen("bolt/themes", "theme", 1))));
    }
    let wanted = text_argument(input, "theme")?.unwrap_or_default();
    for package in theme_packages(&project).map_err(thrown)? {
        let name = package.rsplit('/').next().unwrap_or_default();
        if wanted.is_empty() || wanted == name {
            let target = format!("theme/{name}");
            folders.push((package, target));
        }
    }
    install(context, &kind, &folders, input, output)
}
