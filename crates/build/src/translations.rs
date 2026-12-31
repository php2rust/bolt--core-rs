//! Reads the translations of a site when it is built, as the cache of
//! Symfony's translator does.

use std::error::Error;
use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::value::{PhpArray, Value, json};
use symfony_form::translations as form;
use symfony_security_core::translations as security;
use symfony_translation::loader::{LoaderInterface, XliffFileLoader};
use symfony_translation::message_catalogue::MessageCatalogue;
use symfony_validator::translations as validator;

/// The messages in the files of the folders, such as `messages.en.xlf`, as a
/// JSON object by locale, domain and key. A later folder replaces the messages
/// of the folders before it.
///
/// # Errors
///
/// A folder or a file cannot be read.
pub fn translations(folders: &[&Path]) -> Result<String, Box<dyn Error>> {
    let mut texts = Texts::default();
    for folder in folders {
        texts.add_folder(folder)?;
    }
    texts.into_json()
}

/// The messages of a folder, with those of Symfony for forms, for the
/// validation and for the sign-in, in the locales of the folder.
///
/// # Errors
///
/// The folder or a file cannot be read.
pub fn core_translations(folder: &Path) -> Result<String, Box<dyn Error>> {
    let mut own = Texts::default();
    own.add_folder(folder)?;
    let mut texts = Texts::default();
    for (domain, catalogues) in [
        (validator::DOMAIN, validator::CATALOGUES),
        (form::DOMAIN, form::CATALOGUES),
        (security::DOMAIN, security::CATALOGUES),
    ] {
        for (locale, contents) in catalogues {
            if own.0.get_bytes(locale.as_bytes()).is_some() {
                texts.add(contents.as_bytes(), locale, domain)?;
            }
        }
    }
    texts.add_folder(folder)?;
    texts.into_json()
}

/// The messages by locale, domain and key.
#[derive(Default)]
struct Texts(PhpArray);

impl Texts {
    fn add_folder(&mut self, folder: &Path) -> Result<(), Box<dyn Error>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(folder)? {
            files.push(entry?.path());
        }
        files.sort();
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let mut parts = name.split('.');
            let (Some(domain), Some(locale), Some("xlf" | "xliff"), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            self.add(file.to_string_lossy().as_bytes(), locale, domain)?;
        }
        Ok(())
    }

    /// Adds a file: its path or its contents.
    fn add(&mut self, resource: &[u8], locale: &str, domain: &str) -> Result<(), Box<dyn Error>> {
        let catalogue: MessageCatalogue = XliffFileLoader::new(Vec::new())
            .load(resource, locale.as_bytes(), domain.as_bytes())
            .map_err(|error| format!("{domain}.{locale}: {error}"))?;
        let messages = catalogue.all(Some(domain.as_bytes()));
        let mut domains = part(&self.0, locale);
        let mut held = part(&domains, domain);
        for (key, message) in &messages {
            held.insert(key.clone(), message.clone());
        }
        domains.insert(domain, held.into());
        self.0.insert(locale, domains.into());
        Ok(())
    }

    fn into_json(self) -> Result<String, Box<dyn Error>> {
        let encoded = json::encode(&self.0.into(), json::JSON_UNESCAPED_UNICODE, 512)
            .map_err(|error| format!("{error:?}"))?;
        Ok(encoded.json.ok_or("The translations are not JSON")?)
    }
}

fn part(array: &PhpArray, name: &str) -> PhpArray {
    match array.get_bytes(name.as_bytes()) {
        Some(Value::Array(part)) => part.clone(),
        _ => PhpArray::new(),
    }
}
