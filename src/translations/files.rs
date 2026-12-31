//! The files with translations in the folder `translations` of a site:
//! `FileStorage` of `php-translation/symfony-storage`, with the formats of
//! `Resources/config/translation.php` of `FrameworkBundle`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, php_array};
use symfony_translation::dumper::{self, DumperInterface};
use symfony_translation::loader::{self, LoaderInterface};
use symfony_translation::message_catalogue::MessageCatalogue;
use symfony_translation::reader::{TranslationReader, TranslationReaderInterface as _};
use symfony_translation::writer::{TranslationWriter, TranslationWriterInterface as _};

use crate::entity::Outcome;

/// The folder in the folder of the site.
const FOLDER: &str = "translations";
/// The part of a name for the messages in the format of ICU.
const ICU: &str = "+intl-icu";
/// `xliff_version`.
const XLIFF: &str = "2.0";

/// Two changes at the same time would lose one of them.
static CHANGE: Mutex<()> = Mutex::new(());

/// The programs that read each format.
pub fn loaders() -> [(&'static str, Arc<dyn LoaderInterface>); 10] {
    let yaml = Arc::new(loader::YamlFileLoader::new());
    let xliff = Arc::new(loader::XliffFileLoader::new(Vec::new()));
    [
        ("yaml", Arc::<loader::YamlFileLoader>::clone(&yaml)),
        ("yml", yaml),
        ("xlf", Arc::<loader::XliffFileLoader>::clone(&xliff)),
        ("xliff", xliff),
        ("po", Arc::new(loader::PoFileLoader)),
        ("mo", Arc::new(loader::MoFileLoader)),
        ("ts", Arc::new(loader::QtFileLoader)),
        ("csv", Arc::new(loader::CsvFileLoader::new())),
        ("ini", Arc::new(loader::IniFileLoader)),
        ("json", Arc::new(loader::JsonFileLoader)),
    ]
}

fn dumpers() -> [(&'static str, Arc<dyn DumperInterface>); 10] {
    [
        ("yaml", Arc::new(dumper::YamlFileDumper::new("yaml"))),
        ("yml", Arc::new(dumper::YamlFileDumper::new("yml"))),
        ("xlf", Arc::new(dumper::XliffFileDumper::new("xlf"))),
        ("xliff", Arc::new(dumper::XliffFileDumper::new("xliff"))),
        ("po", Arc::new(dumper::PoFileDumper::new())),
        ("mo", Arc::new(dumper::MoFileDumper::new())),
        ("ts", Arc::new(dumper::QtFileDumper::new())),
        ("csv", Arc::new(dumper::CsvFileDumper::new())),
        ("ini", Arc::new(dumper::IniFileDumper::new())),
        ("json", Arc::new(dumper::JsonFileDumper::new())),
    ]
}

fn thrown(error: &symfony_translation::exception::Error) -> Thrown {
    let message = String::from_utf8_lossy(error.get_message()).into_owned();
    Thrown::new("RuntimeException", message, error.get_code())
}

/// The folder with the translations of a site.
#[derive(Clone, Debug)]
pub struct Folder {
    project: PathBuf,
    path: PathBuf,
}

/// One file, such as `messages.en.xlf`.
pub struct File {
    pub path: PathBuf,
    pub domain: String,
    pub locale: String,
    pub format: String,
}

impl Folder {
    pub fn of(project: &Path) -> Self {
        Self {
            project: project.to_owned(),
            path: project.join(FOLDER),
        }
    }

    /// `translation.webui.file_base_path`: the folder of the site.
    pub fn base(&self) -> String {
        format!("{}/", self.project.display())
    }

    /// The files in the sequence of their names, as Symfony finds them.
    pub fn files(&self) -> Vec<File> {
        let entries = fs::read_dir(&self.path).into_iter().flatten().flatten();
        let mut files: Vec<File> = entries
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?;
                let mut parts = name.splitn(3, '.').map(str::to_owned);
                let (domain, locale, format) = (parts.next()?, parts.next()?, parts.next()?);
                Some(File {
                    path,
                    domain,
                    locale,
                    format,
                })
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files
    }

    /// The names, the sizes and the times of the files. They are different
    /// after a change.
    pub fn state(&self) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
        let files = self.files().into_iter().map(|file| {
            let data = fs::metadata(&file.path).ok();
            let size = data.as_ref().map_or(0, fs::Metadata::len);
            let time = data.and_then(|data| data.modified().ok());
            (file.path, size, time)
        });
        files.collect()
    }

    /// `FileStorage::getCatalogue()`: the messages in one locale.
    pub fn catalogue(&self, locale: &str) -> Outcome<MessageCatalogue> {
        let catalogue = MessageCatalogue::new(locale, PhpArray::new());
        let mut reader = TranslationReader::new();
        for (format, loader) in loaders() {
            reader.add_loader(format, loader);
        }
        let folder = self.path.to_string_lossy();
        let read = reader.read(folder.as_bytes(), &catalogue);
        read.map_err(|error| thrown(&error))?;
        Ok(catalogue)
    }

    /// `create()`: adds a message when there is none with this key.
    pub fn create(&self, message: &Message<'_>) -> Outcome<()> {
        self.change(message, |catalogue| {
            let is_new = !catalogue.defines(message.key.as_bytes(), message.domain.as_bytes());
            if is_new {
                message.set(catalogue);
            }
            is_new
        })
    }

    /// `update()`: replaces a message, or adds it.
    pub fn update(&self, message: &Message<'_>) -> Outcome<()> {
        self.change(message, |catalogue| {
            message.set(catalogue);
            true
        })
    }

    /// `delete()`.
    pub fn delete(&self, message: &Message<'_>) -> Outcome<()> {
        self.change(message, |catalogue| {
            let domain = message.domain.as_bytes();
            let mut messages = catalogue.all(Some(domain));
            messages.remove(&message.key.into());
            catalogue.replace(&messages, domain);
            true
        })
    }

    /// Changes the messages of a locale. `change` says if there is something
    /// to write.
    fn change(
        &self,
        message: &Message<'_>,
        change: impl FnOnce(&MessageCatalogue) -> bool,
    ) -> Outcome<()> {
        let _guard = CHANGE.lock().unwrap_or_else(PoisonError::into_inner);
        let catalogue = self.catalogue(message.locale)?;
        if change(&catalogue) {
            self.write(&catalogue, message.locale, message.domain)?;
        }
        Ok(())
    }

    /// `writeCatalogue()`: writes the files that had the messages, or a new
    /// one.
    fn write(&self, catalogue: &MessageCatalogue, locale: &str, domain: &str) -> Outcome<()> {
        let mut writer = TranslationWriter::new();
        for (format, dumper) in dumpers() {
            writer.add_dumper(format, dumper);
        }
        let write = |folder: &str, format: &str| {
            let options = php_array!["xliff_version" => XLIFF, "path" => folder];
            let written = writer.write(catalogue, format, &options);
            written.map_err(|error| thrown(&error))
        };
        let mut is_written = false;
        for resource in catalogue.get_resources() {
            let path = String::from_utf8_lossy(&resource.to_string()).into_owned();
            let Some((folder, name)) = path.rsplit_once('/') else {
                continue;
            };
            let format = [ICU, ""].iter().find_map(|kind| {
                let start = format!("{domain}{kind}.{locale}.");
                name.strip_prefix(&start)
            });
            let is_format = |format: &&str| format.bytes().all(|byte| byte.is_ascii_lowercase());
            if let Some(format) = format.filter(is_format) {
                write(folder, format)?;
                is_written = true;
            }
        }
        if is_written {
            return Ok(());
        }
        write(&self.path.to_string_lossy(), "xlf")
    }
}

/// `Message`: one text in one language.
#[derive(Clone, Copy, Debug)]
pub struct Message<'a> {
    pub locale: &'a str,
    pub domain: &'a str,
    pub key: &'a str,
    pub text: &'a str,
}

impl Message<'_> {
    fn set(&self, catalogue: &MessageCatalogue) {
        let domain = self.domain.as_bytes();
        catalogue.set(self.key.as_bytes(), self.text.as_bytes(), domain);
    }
}
