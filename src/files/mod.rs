//! Port of `src/Configuration/FileLocations.php`, `FileLocation.php` and
//! `src/Utils/PathCanonicalize.php`: the folders whose files a user can manage.

use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value, php_array};
use symfony_filesystem::{Error, Path};
use symfony_finder::{Finder, SplFileInfo};

use crate::configuration::Config;
use crate::entity::Outcome;
use crate::excerpt::excerpt;

pub mod index;
pub mod media;
pub mod upload;

/// The length of the text that says what is in a file.
const SUMMARY_LENGTH: i64 = 300;

/// An error of the Filesystem component as PHP throws it.
pub fn failed(error: &Error) -> Thrown {
    Thrown::new(error.class().name(), error.to_string(), 0)
}

fn text(path: Result<Vec<u8>, Error>) -> Outcome<String> {
    let path = path.map_err(|error| failed(&error))?;
    Ok(String::from_utf8_lossy(&path).into_owned())
}

/// `Path::canonicalize()`.
pub fn clean(path: &str) -> Outcome<String> {
    text(Path::canonicalize(path.as_bytes()))
}

/// `Path::makeRelative()`.
pub fn relative(path: &str, base: &str) -> Outcome<String> {
    text(Path::make_relative(path.as_bytes(), base.as_bytes()))
}

/// `PathCanonicalize::canonicalize()`: the path of a file in a folder. A file
/// outside of the folder is an exception.
pub fn canonicalize(folder: &str, filename: &str) -> Outcome<String> {
    let path = clean(&format!("{folder}/{filename}"))?;
    if relative(&path, folder)?.starts_with("..") {
        return Err(Thrown::new(
            "Exception",
            format!("You are not allowed to access path {path}"),
            0,
        ));
    }
    Ok(path)
}

/// `FileLocation`: a folder with files that a user can manage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLocation {
    /// The name in addresses and permissions, such as `files`.
    pub key: &'static str,
    /// The name for people.
    pub name: &'static str,
    /// The absolute path of the folder.
    pub folder: String,
    /// Whether the page has a list of all files, also those in subfolders.
    pub show_all: bool,
    /// The icon on the page.
    pub icon: &'static str,
}

impl FileLocation {
    /// `FileLocations::get()`: `None` when there is no such location.
    pub fn of(config: &Config, key: &str) -> Outcome<Option<Self>> {
        let (key, name, show_all, icon) = match key {
            "config" => ("config", "Configuration files", true, "cog"),
            "files" => ("files", "Content files", false, "archive"),
            "themes" => ("themes", "Theme files", false, "scroll"),
            _ => return Ok(None),
        };
        Ok(Some(Self {
            key,
            name,
            folder: config.paths().resolve(key)?,
            show_all,
            icon,
        }))
    }

    /// `FilemanagerController::buildIndex()`: all files, with the start of
    /// their text.
    pub fn all_files(&self) -> Outcome<PhpArray> {
        let mut finder = Finder::new();
        let folder = clean(&self.folder)?;
        let files = finder
            .r#in(folder)
            .and_then(|finder| finder.depth("< 5"))
            .and_then(|finder| finder.sort_by_name(false).files().get_iterator());
        let mut entries = PhpArray::new();
        for file in files.map_err(|error| error.to_thrown())? {
            let entry = file.and_then(|file| Self::entry(&file));
            drop(entries.push(entry.map_err(|error| error.to_thrown())?.into()));
        }
        Ok(entries)
    }

    fn entry(file: &SplFileInfo) -> Result<PhpArray, symfony_finder::Error> {
        let contents = file.get_contents()?;
        let contents = String::from_utf8_lossy(&contents)
            .replace("<?php", "")
            .replace("# ", "")
            .replace('\n', " \n");
        let filename = String::from_utf8_lossy(file.get_relative_pathname());
        Ok(php_array![
            "filename" => filename.as_ref(),
            "description" => excerpt(&contents, SUMMARY_LENGTH, None),
        ])
    }
}

impl PhpObject for FileLocation {
    fn class(&self) -> &'static str {
        "Bolt\\Configuration\\FileLocation"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn methods(&self) -> Vec<String> {
        ["getKey", "getName", "getIcon", "getBasepath", "isShowAll"]
            .map(str::to_owned)
            .to_vec()
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Outcome<Value>> {
        Some(Ok(match name.to_ascii_lowercase().as_str() {
            "getkey" => self.key.into(),
            "getname" => self.name.into(),
            "geticon" => self.icon.into(),
            "getbasepath" => self.folder.as_str().into(),
            "isshowall" => self.show_all.into(),
            _ => return None,
        }))
    }
}
