//! Port of `Catalogue/CatalogueManager.php`, `Model/CatalogueMessage.php` and
//! `Model/Metadata.php` of `php-translation/symfony-bundle`: the messages for
//! the page with the translations.

use php2rs_compatibility_tools::value::{PhpArray, Value, ops, php_array};
use symfony_translation::message_catalogue::MessageCatalogue;

use crate::support::arr;

/// The messages in some locales.
pub struct Catalogues(pub Vec<(String, MessageCatalogue)>);

impl Catalogues {
    /// `getDomains()`: those of the first locale.
    pub fn domains(&self) -> PhpArray {
        let first = self.0.first();
        first.map_or_else(PhpArray::new, |(_, catalogue)| catalogue.get_domains())
    }

    /// `getMessages()`, in the sequence of the keys.
    pub fn messages(&self, locale: &str, domain: &str) -> PhpArray {
        let held = self.0.iter().find(|(name, _)| name == locale);
        let Some((_, catalogue)) = held else {
            return PhpArray::new();
        };
        let messages = catalogue.all(Some(domain.as_bytes()));
        let mut messages: Vec<(String, &Value)> = messages
            .iter()
            .map(|(key, text)| (arr::key_text(key), text))
            .collect();
        messages.sort_by(|(a, _), (b, _)| a.cmp(b));
        PhpArray::list(messages.into_iter().map(|(key, text)| {
            let notes = Notes::of(catalogue, &key, domain);
            let state = notes.first("state");
            php_array![
                "key" => key.as_str(),
                "domain" => domain,
                "locale" => locale,
                "message" => arr::text(text),
                "otherTranslations" => self.others(locale, domain, &key),
                "sourceLocations" => notes.sources(),
                "new" => state.as_deref() == Some("new"),
                "obsolete" => state.as_deref() == Some("obsolete"),
                "approved" => notes.first("approved").as_deref() == Some("true"),
            ]
            .into()
        }))
    }

    /// `getOtherTranslations()`.
    fn others(&self, locale: &str, domain: &str, key: &str) -> PhpArray {
        let (key, domain) = (key.as_bytes(), domain.as_bytes());
        let mut texts = PhpArray::new();
        for (name, catalogue) in &self.0 {
            if name != locale && catalogue.has(key, domain) {
                texts.insert(name.as_str(), catalogue.get(key, domain).into());
            }
        }
        texts
    }
}

/// The notes about a message, those with the smallest number first.
struct Notes(Vec<PhpArray>);

impl Notes {
    fn of(catalogue: &MessageCatalogue, key: &str, domain: &str) -> Self {
        let data = catalogue.get_metadata(key.as_bytes(), domain.as_bytes());
        let notes = arr::isset(&arr::cast(&data), "notes").map_or_default(arr::cast);
        let mut notes: Vec<PhpArray> = notes.values().map(arr::cast).collect();
        notes.sort_by_key(|note| arr::isset(note, "priority").map_or(1, ops::to_int));
        Self(notes)
    }

    fn contents(&self, category: &str) -> impl Iterator<Item = String> {
        self.0
            .iter()
            .filter(move |note| arr::text_of(note, "category") == category)
            .filter_map(|note| arr::isset(note, "content").map(arr::text))
    }

    fn first(&self, category: &str) -> Option<String> {
        self.contents(category).next()
    }

    /// `getSourceLocations()`: the places of the message in the code.
    fn sources(&self) -> PhpArray {
        PhpArray::list(self.contents("file-source").map(|place| {
            let (path, line) = place.split_once(':').unwrap_or((&place, ""));
            php_array!["path" => path, "line" => line].into()
        }))
    }
}
