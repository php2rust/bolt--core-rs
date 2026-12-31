//! Port of `src/Twig/AssetsExtension.php`, `CommonExtension.php`,
//! `FrontendMenuExtension.php`, `WidgetExtension.php` and of the addresses of
//! `HtmlExtension.php`.

use std::path::PathBuf;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use symfony_error_handler::error_renderer::file_link_formatter::FileLinkFormatter;
use symfony_twig_bridge::extension::asset_extension::AssetExtension;
use symfony_twig_bridge::service::{extension_of, thrown};
use twig::runtime::{Call, Context, R};

use crate::canonical::Link;
use crate::encore::Kind;
use crate::entity::{Content, Outcome};
use crate::locale::html_lang;
use crate::support::arr;
use crate::support::collection::{COLLECTION, Collection, unwrap};
use crate::twig::{Arguments, or_null, render};
use crate::{backend_menu, menu as menus, presentation, site};

/// `getAssetUrl()`: a file of the theme, or of the public folder when the
/// theme does not have it.
pub fn asset(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let path = arguments.text(0)?;
    let package = arguments.optional_text(1)?;
    let assets = extension_of::<AssetExtension>(call.env, AssetExtension::CLASS)?;
    let url = |package: Option<&str>| -> R<String> {
        let url = assets.get_asset_url(path.as_bytes(), package.map(str::as_bytes))?;
        Ok(url.to_string_lossy().into_owned())
    };
    let own = url(package.as_deref())?;
    let services = site::current()?.services()?;
    let exists = |url: &str| {
        let mut file = PathBuf::from(services.public_folder());
        file.push(url.trim_start_matches('/'));
        file.exists()
    };
    if package.is_none() && !exists(&own) {
        let public = url(Some("public"))?;
        if exists(&public) {
            return Ok(public.into());
        }
    }
    Ok(own.into())
}

/// `canonical()`.
pub fn canonical(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let route = arguments.optional_text(0)?;
    let link = route.filter(|route| !route.is_empty()).map(|route| Link {
        route,
        parameters: arguments.array(1),
    });
    let services = site::current()?.services()?;
    Ok(or_null(services.canonical(link)?))
}

/// `absoluteLink()`.
pub fn absolute_link(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let link = Arguments(arguments).text(0)?;
    Ok(presentation::absolute_link(&link).into())
}

/// `generateSecret()`: the code in the address of a preview.
pub fn secret(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let slug = Arguments(arguments).text(0)?;
    Ok(site::current()?.services()?.secret_for(&slug)?.into())
}

/// `dump()`: nothing, as on each public site.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn dump(_: &Call<'_>, _arguments: Vec<Value>) -> R {
    Ok(Value::Null)
}

/// `renderMenu()`.
pub fn menu(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let name = arguments.optional_text(0)?;
    let mut context = Context::new();
    context.insert("menu", menus::build(name.as_deref())?.into());
    context.insert("class", arguments.value(2).clone());
    context.insert("withsubmenus", arguments.value(3).clone());
    Ok(render(call.env, &arguments.text(1)?, context)?.into())
}

/// `getMenu()`.
pub fn menu_array(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let name = Arguments(arguments).optional_text(0)?;
    Ok(menus::build(name.as_deref())?.into())
}

/// `listwidgets()`: each widget is an array with its name and its priority.
pub fn list_widgets(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let target = Arguments(arguments).text(0)?;
    let services = site::current()?.services()?;
    let widgets = services.widgets().for_target(&target);
    let widgets = widgets.iter().map(|widget| {
        let mut entry = PhpArray::new();
        entry.insert("name", widget.name().into());
        entry.insert("priority", widget.priority().into());
        Value::from(entry)
    });
    Ok(Collection::value(COLLECTION, PhpArray::list(widgets)))
}

fn number_of_widgets(arguments: Vec<Value>) -> Outcome<usize> {
    let target = Arguments(arguments).text(0)?;
    let services = site::current()?.services()?;
    Ok(services.widgets().for_target(&target).len())
}

/// `countwidgets()`.
pub fn count_widgets(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let count = number_of_widgets(arguments)?;
    Ok(Value::Int(i64::try_from(count).unwrap_or(i64::MAX)))
}

/// `hasWidgets()`.
pub fn has_widgets(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(Value::Bool(number_of_widgets(arguments)? > 0))
}

/// `renderWidgetsForTarget()`.
pub fn widgets(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let services = site::current()?.services()?;
    let html =
        services
            .widgets()
            .render_target(call.env, &arguments.text(0)?, &arguments.array(1))?;
    Ok(html.into())
}

/// `renderWidgetByName()`.
pub fn widget(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let services = site::current()?.services()?;
    let html =
        services
            .widgets()
            .render_name(call.env, &arguments.text(0)?, &arguments.array(1))?;
    Ok(html.into())
}

/// `framework.ide` of `bolt/project`: the program that opens the files.
const IDE: &[u8] = b"phpstorm";

/// `CodeExtension::getFileLink()` of Symfony: the address of a line in a file.
pub fn file_link(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let line = ops::to_int(arguments.value(1));
    let address = FileLinkFormatter::new(Some(IDE)).format(arguments.text(0)?.as_bytes(), line);
    Ok(address.map_or(Value::Bool(false), Value::from))
}

/// `isCurrent()`: whether a record, an entry of a menu or a locale is that
/// of the page.
pub fn is_current(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let is_current = if let Some(content) = arguments.content(0) {
        is_current_record(call, &content)?
    } else {
        match unwrap(arguments.value(0)) {
            Value::Array(item) => match item.get_bytes(b"uri") {
                Some(uri) => is_current_address(&arr::text(uri))?,
                None => is_current_locale(&arr::text_of(&item, "code"))?,
            },
            Value::String(locale) => is_current_locale(&locale.to_string_lossy())?,
            _ => false,
        }
    };
    Ok(Value::Bool(is_current))
}

/// `ContentExtension::isCurrent()`.
fn is_current_record(call: &Call<'_>, content: &Content) -> Outcome<bool> {
    if let Some(record) = call.env.globals().get_bytes(b"record") {
        return Ok(presentation::is_same(content, record));
    }
    let request = site::current()?.services()?.request();
    let Some(link) = crate::canonical::route_of(&request) else {
        return Ok(false);
    };
    let mut slug = content.slug(None)?.unwrap_or_default();
    if slug.is_empty() {
        slug = content.id()?.map_or_default(|id| id.to_string());
    }
    let has = |name: &str, value: &str| {
        arr::isset(&link.parameters, name).is_some_and(|held| arr::text(held) == value)
    };
    Ok(has("slugOrId", &slug) && has("contentTypeSlug", &content.content_type_singular_slug()?))
}

/// `FrontendMenuExtension::isCurrent()`.
fn is_current_address(uri: &str) -> Outcome<bool> {
    let services = site::current()?.services()?;
    let path = crate::canonical::path_info(&services.request());
    Ok(uri == path.replace(&format!("/{}/", services.locale()), "/"))
}

fn is_current_locale(code: &str) -> Outcome<bool> {
    let is_name = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_lowercase());
    let is_code = match code.split_once(['-', '_']) {
        Some((language, region)) => is_name(language) && is_name(region),
        None => is_name(code),
    };
    Ok(is_code && html_lang()? == code)
}

fn encore_tags(call: &Call<'_>, arguments: Vec<Value>, kind: Kind) -> R {
    let entry = Arguments(arguments).text(0)?;
    let services = site::current()?.services()?;
    let assets = extension_of::<AssetExtension>(call.env, AssetExtension::CLASS)?;
    let folder = services.public_folder();
    let address = |file: &str| {
        let address = assets
            .get_asset_url(file.as_bytes(), None)
            .map_err(|error| thrown(&error))?;
        Ok(address.to_string_lossy().into_owned())
    };
    let html = services.encore().tags(folder, address, &entry, kind)?;
    Ok(html.into())
}

/// The class of the error that `redirect()` ends a page with.
pub const REDIRECT: &str = "Bolt\\Twig\\Redirect";

/// `redirect()`: sends the visitor to another page. PHP stops the program
/// here; the port ends the page with an error, which a listener of the kernel
/// turns into the answer.
pub fn redirect(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let path = Arguments(arguments).text(0)?;
    Err(Thrown::new(REDIRECT, path, 0).into())
}

/// `desc` and `meaning` of the translation extractor: notes for the
/// translators, which do not change the text.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn note(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(Arguments(arguments).value(0).clone())
}

/// `encore_entry_script_tags()`.
pub fn script_tags(call: &Call<'_>, arguments: Vec<Value>) -> R {
    encore_tags(call, arguments, Kind::Script)
}

/// `encore_entry_link_tags()`.
pub fn link_tags(call: &Call<'_>, arguments: Vec<Value>) -> R {
    encore_tags(call, arguments, Kind::Style)
}

fn encore_files(arguments: Vec<Value>, kind: Kind) -> R {
    let entry = Arguments(arguments).text(0)?;
    let services = site::current()?.services()?;
    let files = services.encore();
    let files = files.files(services.public_folder(), &entry, kind)?;
    Ok(PhpArray::list(files.into_iter().map(Value::from)).into())
}

/// `encore_entry_js_files()`.
pub fn script_files(_: &Call<'_>, arguments: Vec<Value>) -> R {
    encore_files(arguments, Kind::Script)
}

/// `encore_entry_css_files()`.
pub fn style_files(_: &Call<'_>, arguments: Vec<Value>) -> R {
    encore_files(arguments, Kind::Style)
}

/// `encore_entry_exists()`.
pub fn entry_exists(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let entry = Arguments(arguments).text(0)?;
    let services = site::current()?.services()?;
    let folder = services.public_folder();
    Ok(services.encore().exists(folder, &entry)?.into())
}

/// `csp_nonce()` of `NelmioSecurityBundle`: one value for each request. The
/// configuration of Bolt has no content security policy, so no header names
/// the value.
pub fn csp_nonce(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let usage = Arguments(arguments).text(0)?;
    if !["script", "style"].contains(&usage.as_str()) {
        let message = "Invalid usage provided";
        return Err(Thrown::new("InvalidArgumentException", message, 0).into());
    }
    Ok(site::current()?.services()?.nonce()?.into())
}

/// `BackendMenuExtension::getAdminMenuArray()`.
pub fn admin_menu(_: &Call<'_>, _: Vec<Value>) -> R {
    Ok(backend_menu::build()?.into())
}
