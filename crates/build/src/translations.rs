//! Reads the translations of a site when it is built, as the cache of
//! Symfony's translator does.

use std::error::Error;
use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::value::{PhpArray, Value, json};
use symfony_translation::loader::{LoaderInterface, XliffFileLoader};

/// The messages in the files of the folders, such as `messages.en.xlf`, as a
/// JSON object by locale, domain and key. A later folder replaces the messages
/// of the folders before it.
///
/// # Errors
///
/// A folder or a file cannot be read.
pub fn translations(folders: &[&Path]) -> Result<String, Box<dyn Error>> {
    let loader = XliffFileLoader::new(Vec::new());
    let mut locales = PhpArray::new();
    for folder in folders {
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
            let path = file.to_string_lossy();
            let catalogue = loader
                .load(path.as_bytes(), locale.as_bytes(), domain.as_bytes())
                .map_err(|error| format!("{path}: {error}"))?;
            let messages = catalogue.all(Some(domain.as_bytes()));
            let mut domains = part(&locales, locale);
            let mut held = part(&domains, domain);
            for (key, message) in &messages {
                held.insert(key.clone(), message.clone());
            }
            domains.insert(domain, held.into());
            locales.insert(locale, domains.into());
        }
    }
    let encoded = json::encode(&locales.into(), json::JSON_UNESCAPED_UNICODE, 512)
        .map_err(|error| format!("{error:?}"))?;
    Ok(encoded.json.ok_or("The translations are not JSON")?)
}

fn part(array: &PhpArray, name: &str) -> PhpArray {
    match array.get_bytes(name.as_bytes()) {
        Some(Value::Array(part)) => part.clone(),
        _ => PhpArray::new(),
    }
}
