//! Port of `src/Menu/FrontendMenuBuilder.php`: the menus of the public pages.
//!
//! PHP keeps a menu in the cache for the time of the setting
//! `caching/frontend_menu`. Here a menu is made for each page.

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};

use crate::entity::{Content, Outcome};
use crate::locale::html_lang;
use crate::repository::content;
use crate::routing::{Target, thrown};
use crate::support::arr;
use crate::{presentation, site};

/// `buildMenu()`: the items of a menu, or of the first menu without a name.
pub fn build(name: Option<&str>) -> Outcome<PhpArray> {
    let site = site::current()?;
    let menus = site.section("menu");
    let menu = match name {
        None => menus.first().map(|(_, menu)| menu),
        Some(name) => arr::isset(&menus, name),
    };
    let menu = menu.ok_or_else(|| {
        let name = name.unwrap_or_default();
        Thrown::new(
            "RuntimeException",
            format!("Tried to build non-existing menu: {name}"),
            0,
        )
    })?;
    items(&arr::cast(menu), &html_lang()?, site.default_locale())
}

fn items(menu: &PhpArray, locale: &str, default_locale: &str) -> Outcome<PhpArray> {
    let mut items = PhpArray::new();
    for (key, item) in menu {
        items.insert(
            key.clone(),
            with_uris(arr::cast(item), locale, default_locale)?.into(),
        );
    }
    Ok(items)
}

/// `setUris()`.
fn with_uris(mut item: PhpArray, locale: &str, default_locale: &str) -> Outcome<PhpArray> {
    let (title, uri) = uri(&arr::text_of(&item, "link"))?;
    item.insert("uri", uri);
    if arr::is_empty(&item, "title") {
        item.insert("title", title.into());
    }
    if let Some(Value::Array(labels)) = arr::isset(&item, "label") {
        let label = [locale, default_locale]
            .iter()
            .find_map(|locale| labels.get_bytes(locale.as_bytes()).cloned())
            .or_else(|| arr::isset(&item, "title").cloned());
        item.insert("label", label.unwrap_or_else(|| "".into()));
    }
    if let Some(Value::Array(submenu)) = arr::isset(&item, "submenu") {
        let submenu = items(submenu, locale, default_locale)?;
        item.insert("submenu", submenu.into());
    }
    Ok(item)
}

/// `generateUri()`: the title and the address of a link in the configuration.
fn uri(link: &str) -> Outcome<(String, Value)> {
    let site = site::current()?;
    let trimmed = link.trim_matches('/');
    if trimmed == "homepage" || trimmed == site.config().text("general/homepage") {
        let services = site.services()?;
        let path = services
            .urls()
            .generate("homepage", PhpArray::new(), Target::Path)
            .map_err(|error| thrown(&error))?;
        return Ok(("Home".to_owned(), path.into()));
    }
    if let Some(content) = record(trimmed)? {
        let title = presentation::title(&content, None, presentation::TITLE_LENGTH)?;
        let link = presentation::link(&content, presentation::Address::Path, None)?;
        return Ok((title, link.map_or(Value::Null, Value::from)));
    }
    Ok((String::new(), presentation::absolute_link(link).into()))
}

/// `getContent()`: the record of a link such as `page/about` or `page/2`.
fn record(link: &str) -> Outcome<Option<Content>> {
    let Some((content_type, slug)) = link.split_once('/') else {
        return Ok(None);
    };
    let is_name = |c: char| c.is_ascii_alphabetic() || matches!(c, '-' | '_');
    let is_slug = |c: char| is_name(c) || c.is_ascii_digit();
    if content_type.is_empty()
        || slug.is_empty()
        || !content_type.chars().all(is_name)
        || !slug.chars().all(is_slug)
    {
        return Ok(None);
    }
    let site = site::current()?;
    let services = site.services()?;
    if let Ok(id) = slug.parse() {
        return content::by_id(services.manager(), id);
    }
    match site.config().content_type(content_type) {
        Some(definition) => {
            let content_type = arr::text_of(definition, "slug");
            content::by_slug(services.manager(), slug, Some(&content_type))
        }
        None => Ok(None),
    }
}
