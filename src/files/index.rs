//! Port of `src/Utils/FilesIndex.php`: the files that a user can choose for a
//! field.

use php2rs_compatibility_tools::value::{PhpArray, php_array};
use symfony_finder::{Error, Finder, SplFileInfo};

use crate::configuration::Config;
use crate::entity::Outcome;
use crate::support::arr;

/// What a list of files is about.
#[derive(Clone, Copy, Debug)]
pub struct Index<'a> {
    /// The absolute path of the folder with the public files.
    pub public: &'a str,
    /// The path of the folder below the public files.
    pub path: &'a str,
    /// The name of the group of the files.
    pub group: &'a str,
    /// The address of the list.
    pub address: &'a str,
}

fn name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl Index<'_> {
    /// `get()`: the folders and then the files; only images when `type` is
    /// `images`.
    pub fn get(&self, config: &Config, kind: &str) -> Outcome<PhpArray> {
        let types = config.get("general/accept_media_types");
        let types = arr::implode(",", &arr::cast(&types.unwrap_or_default()));
        let images = (kind == "images").then(|| format!("*.{{{types}}}"));
        let mut entries = PhpArray::new();
        let folders = self.find(|finder| finder.directories());
        for folder in folders.map_err(|error| error.to_thrown())? {
            drop(entries.push(self.entry("directories", &folder).into()));
        }
        let files = self.find(|finder| match &images {
            Some(pattern) => finder.files().name(pattern),
            None => finder.files(),
        });
        for file in files.map_err(|error| error.to_thrown())? {
            drop(entries.push(self.entry(self.group, &file).into()));
        }
        Ok(entries)
    }

    fn find(&self, select: impl Fn(&mut Finder) -> &mut Finder) -> Result<Vec<SplFileInfo>, Error> {
        let mut finder = Finder::new();
        finder
            .r#in(format!("{}/{}", self.public, self.path))?
            .depth("0")?
            .sort_by_type();
        select(&mut finder).get_iterator()?.collect()
    }

    fn entry(&self, group: &str, file: &SplFileInfo) -> PhpArray {
        php_array![
            "group" => group,
            "value" => format!("{}/{}", self.path, name(file.get_relative_pathname())),
            "text" => name(file.get_filename()),
            "base_url_path" => self.address,
        ]
    }
}
