//! The translator of the user interface: `framework.translator` of
//! `config/packages/translation.yaml`.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, json};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestStack;
use symfony_translation::loader::ArrayLoader;
use symfony_translation::translator::Translator;
use symfony_translation_contracts::TranslatorInterface;

use crate::entity::Outcome;
use crate::support::arr;

/// The translations of Bolt, as JSON that `build.rs` writes.
pub const CORE: &str = include_str!(concat!(env!("OUT_DIR"), "/translations.json"));

/// `framework.translator.fallbacks`.
const FALLBACK: &str = "en";

/// The translator for texts of `bolt_build::translations()`. The messages of a
/// later text replace those of the texts before it.
pub fn translator(texts: &[&str], default_locale: &str) -> Outcome<Translator> {
    let translator = Translator::new(default_locale, None, None, false, PhpArray::new())?;
    translator.set_fallback_locales(&[FALLBACK])?;
    translator.add_loader("array", Arc::new(ArrayLoader));
    for text in texts {
        let locales = json::decode_assoc(text.as_bytes(), 512, false).map_err(|error| {
            Thrown::new("InvalidArgumentException", error.message().to_owned(), 0)
        })?;
        for (locale, domains) in &arr::cast(&locales) {
            for (domain, messages) in &arr::cast(domains) {
                let (locale, domain) = (arr::key_text(locale), arr::key_text(domain));
                translator.add_resource("array", messages.clone(), &locale, Some(&domain))?;
            }
        }
    }
    Ok(translator)
}

/// The translator in the locale of the current request:
/// `LocaleAwareListener`, for a translator that all requests share.
pub struct RequestTranslator {
    shared: Arc<dyn TranslatorInterface>,
    requests: RequestStack,
}

impl RequestTranslator {
    /// A translator for the requests of a stack.
    pub fn new(shared: Arc<dyn TranslatorInterface>, requests: RequestStack) -> Self {
        Self { shared, requests }
    }
}

impl TranslatorInterface for RequestTranslator {
    fn trans(
        &self,
        id: Option<&[u8]>,
        parameters: &PhpArray,
        domain: Option<&str>,
        locale: Option<&str>,
    ) -> Result<PhpString, Thrown> {
        let own = self.get_locale();
        self.shared
            .trans(id, parameters, domain, Some(locale.unwrap_or(&own)))
    }

    fn get_locale(&self) -> String {
        let request = self.requests.get_current_request();
        request.map_or_else(
            || self.shared.get_locale(),
            |request| {
                let locale = request.with(Request::get_locale);
                locale.to_string_lossy().into_owned()
            },
        )
    }
}
