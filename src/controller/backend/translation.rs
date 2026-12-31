//! Port of `Controller/WebUIController.php` of
//! `php-translation/symfony-bundle`: the page with the translations of the
//! site.

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, ops, php_array};
use symfony_http_foundation::request::ContentValue;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::Class;
use symfony_intl::locales::Locales;

use crate::controller::backend::{page, services};
use crate::controller::{Arguments, Page, action, class as class_of, response, throwable};
use crate::entity::Outcome;
use crate::services::Services;
use crate::support::{arr, json};
use crate::translations::files::{Folder, Message};
use crate::translations::messages::Catalogues;

/// The names in `translation.configs` of `bolt/project`. All of them are for
/// the folder `translations` of the site.
const NAMES: [&str; 2] = ["bolt", "site"];

pub(super) fn class() -> Class {
    let place = || {
        ["configName", "locale", "domain"]
            .map(Parameter::new)
            .to_vec()
    };
    let name = Parameter::new("configName").nullable();
    let methods = vec![
        action("indexAction", vec![name], |arguments| {
            index(arguments.optional_text(1).as_deref())
        }),
        action("showAction", place(), show),
        action("createAction", place(), |arguments| {
            change(arguments, &Change::Create)
        }),
        action("editAction", place(), |arguments| {
            change(arguments, &Change::Edit)
        }),
        action("deleteAction", place(), |arguments| {
            change(arguments, &Change::Delete)
        }),
    ];
    class_of(
        "Translation\\Bundle\\Controller\\WebUIController",
        None,
        methods,
    )
}

/// `getConfiguration()`.
fn known(name: &str) -> Outcome<&'static str> {
    let [first, _] = NAMES;
    if matches!(name, "" | "0" | "default") {
        return Ok(first);
    }
    if let Some(known) = NAMES.into_iter().find(|known| *known == name) {
        return Ok(known);
    }
    let message = format!("No configuration found for \"{name}\"");
    Err(Thrown::new("InvalidArgumentException", message, 0))
}

/// `getCatalogues()`: the messages in all the locales.
fn catalogues(services: &Services) -> Outcome<Catalogues> {
    let folder = services.translations();
    let locales = services.locales().iter();
    let catalogues = locales.map(|locale| Ok((locale.clone(), folder.catalogue(locale)?)));
    catalogues.collect::<Outcome<_>>().map(Catalogues)
}

/// `indexAction()`: how much of the messages each language has.
fn index(name: Option<&str>) -> Page {
    let name = known(name.unwrap_or_default()).map_err(throwable)?;
    let services = services()?;
    let catalogues = catalogues(&services).map_err(throwable)?;
    let (mut sizes, mut largest, mut names) = (PhpArray::new(), PhpArray::new(), PhpArray::new());
    let mut largest_size = 1;
    let mut rows = Vec::new();
    for (locale, catalogue) in &catalogues.0 {
        let domains = catalogue.all(None);
        let mut size = 0;
        for (domain, messages) in &domains {
            let count = i64::try_from(arr::cast(messages).len()).unwrap_or(i64::MAX);
            size += count;
            let held = largest.get(domain).map_or(0, ops::to_int);
            largest.insert(domain.clone(), count.max(held).into());
        }
        largest_size = largest_size.max(size);
        sizes.insert(locale.as_str(), size.into());
        let language = Locales::get_name(locale, Some("en"));
        let language = language.unwrap_or_else(|_| locale.clone());
        names.insert(locale.as_str(), language.into());
        rows.push(php_array!["locale" => locale.as_str(), "all" => domains].into());
    }
    page(
        "@Translation/WebUI/index.html.twig",
        php_array![
            "catalogues" => PhpArray::list(rows),
            "catalogueSize" => sizes,
            "maxDomainSize" => largest,
            "maxCatalogueSize" => largest_size,
            "localeMap" => names,
            "configName" => name,
            "configNames" => PhpArray::list(NAMES.map(Into::into)),
        ],
    )
}

/// `showAction()`: the messages of one file.
fn show(arguments: &Arguments<'_>) -> Page {
    let name = known(&arguments.text(1)).map_err(throwable)?;
    let (locale, domain) = (arguments.text(2), arguments.text(3));
    let services = services()?;
    let catalogues = catalogues(&services).map_err(throwable)?;
    let locales = services.locales().iter().map(|name| name.as_str().into());
    page(
        "@Translation/WebUI/show.html.twig",
        php_array![
            "messages" => catalogues.messages(&locale, &domain),
            "domains" => catalogues.domains(),
            "currentDomain" => domain,
            "locales" => PhpArray::list(locales),
            "currentLocale" => locale,
            "configName" => name,
            "configNames" => PhpArray::list(NAMES.map(Into::into)),
            "allow_create" => true,
            "allow_delete" => true,
            "file_base_path" => services.translations().base(),
        ],
    )
}

enum Change {
    Create,
    Edit,
    Delete,
}

fn text(message: &str, status: i64) -> Page {
    response(message.as_bytes().to_vec(), status)
}

/// `getMessageFromRequest()`: the key and the text.
fn sent(request: &RequestHandle) -> (String, String) {
    let content = match request.with_mut(|request| request.get_content(false)) {
        Ok(ContentValue::String(content)) => content,
        _ => PhpString::default(),
    };
    let data = json::decode_any(content.as_bytes()).map_or_default(|data| arr::cast(&data));
    (arr::text_of(&data, "key"), arr::text_of(&data, "message"))
}

/// `createAction()`, `editAction()` and `deleteAction()`.
fn change(arguments: &Arguments<'_>, change: &Change) -> Page {
    let (locale, domain) = (arguments.text(2), arguments.text(3));
    let (key, message) = sent(&arguments.request()?);
    let is_text_needed = !matches!(change, Change::Delete);
    if key.is_empty() || (is_text_needed && message.is_empty()) {
        return text("Validation of the translation message failed.", 400);
    }
    known(&arguments.text(1)).map_err(throwable)?;
    let services = services()?;
    let folder: &Folder = services.translations();
    let message = Message {
        locale: &locale,
        domain: &domain,
        key: &key,
        text: &message,
    };
    let (changed, answer) = match change {
        Change::Create => (folder.create(&message), None),
        Change::Edit => (folder.update(&message), Some("Translation updated")),
        Change::Delete => (folder.delete(&message), Some("Message was deleted")),
    };
    if let Err(error) = changed {
        return text(&error.message.to_string_lossy(), 400);
    }
    if let Some(answer) = answer {
        return text(answer, 200);
    }
    let message = php_array!["key" => message.key, "translation" => message.text];
    page(
        "@Translation/WebUI/create.html.twig",
        php_array!["message" => message],
    )
}
