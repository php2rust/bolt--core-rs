//! Port of `src/Canonical.php`: the one address of a page, and the links
//! without the default locale.

use php2rs_compatibility_tools::value::url::parse_url;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_routing::exception::{Class, Error};

use crate::entity::Outcome;
use crate::routing::{Target, Urls, thrown};
use crate::site;
use crate::support::arr;

/// The address of the page of a request.
#[derive(Clone, Debug, Default)]
pub struct Canonical {
    base: Option<String>,
    path: Option<String>,
}

/// A route with its parameters.
#[derive(Clone, Debug)]
pub struct Link {
    /// The name of the route.
    pub route: String,
    /// The parameters.
    pub parameters: PhpArray,
}

impl Canonical {
    /// `get()`: the address of the page, or of another route. `None` when the
    /// request has no route, as for a page that was not found.
    pub fn get(
        &mut self,
        urls: &Urls,
        request: &RequestHandle,
        link: Option<Link>,
    ) -> Outcome<Option<String>> {
        let Some(path) = self.path_of(urls, request, link)? else {
            return Ok(None);
        };
        if self.base.is_none() {
            self.base = Some(base(request)?);
        }
        let base = self.base.as_deref().unwrap_or_default();
        Ok(Some(format!("{base}{path}")))
    }

    /// `get()` without the name of the site.
    pub fn path_of(
        &mut self,
        urls: &Urls,
        request: &RequestHandle,
        link: Option<Link>,
    ) -> Outcome<Option<String>> {
        let Some(own) = route_of(request) else {
            return Ok(None);
        };
        if let Some(link) = link {
            return self::link(urls, request, link).map(Some);
        }
        if self.path.is_none() {
            self.path = Some(self::link(urls, request, own)?);
        }
        Ok(self.path.clone())
    }

    /// `setPath()`.
    pub fn set_link(&mut self, urls: &Urls, request: &RequestHandle, link: Link) -> Outcome<()> {
        self.path = Some(self::link(urls, request, link)?);
        Ok(())
    }
}

/// The route of a request, `None` when no route was found.
pub fn route_of(request: &RequestHandle) -> Option<Link> {
    request.with(|request| {
        let route = arr::text_of(request.attributes().all(), "_route");
        (!route.is_empty()).then(|| Link {
            route,
            parameters: arr::isset(request.attributes().all(), "_route_params")
                .map_or_default(arr::cast),
        })
    })
}

/// `setRequest()`: the start of each address, from the setting `canonical`
/// or from the request.
pub(crate) fn base(request: &RequestHandle) -> Outcome<String> {
    let own = request
        .with_mut(Request::get_scheme_and_http_host)
        .map_or_default(|own| own.to_string_lossy().into_owned());
    let mut address = site::current()?.config().text("general/canonical");
    if address.is_empty() {
        address.clone_from(&own);
    }
    if !address.starts_with("http") {
        let scheme = own.split("://").next().unwrap_or("http");
        address = format!("{scheme}://{address}");
    }
    let Some((scheme, host, port)) =
        parse_url(address.as_bytes()).and_then(|url| Some((url.scheme?, url.host?, url.port)))
    else {
        return Ok(own);
    };
    let mut base = format!(
        "{}://{}",
        String::from_utf8_lossy(&scheme),
        String::from_utf8_lossy(&host)
    );
    if let Some(port) = port.filter(|port| *port != 0) {
        base = format!("{base}:{port}");
    }
    Ok(base)
}

/// `generateLink()`: the path of a route. The default locale is left out,
/// and a route that cannot be made gives the path of the request.
pub fn link(urls: &Urls, request: &RequestHandle, link: Link) -> Outcome<String> {
    let Link {
        mut route,
        mut parameters,
    } = link;
    let site = site::current()?;
    let has_default_locale =
        arr::isset(&parameters, "_locale") == Some(&Value::from(site.default_locale()));
    let removes = site
        .config()
        .get("general/localization/remove_default_locale_on_canonical")
        .is_none_or(|value| value.is_truthy());
    if removes && has_default_locale {
        parameters.remove(&"_locale".into());
        let without_locale = route.replace("_locale", "");
        if urls.has(&without_locale) {
            route = without_locale;
        }
    }
    if !urls.has_variable(&route, "contentTypeSlug") {
        parameters.remove(&"contentTypeSlug".into());
    }
    match urls.generate(&route, parameters, Target::Path) {
        Ok(path) => Ok(path),
        Err(error) if is_expected(&error) => Ok(path_info(request)),
        Err(error) => Err(thrown(&error)),
    }
}

fn is_expected(error: &Error) -> bool {
    matches!(
        error.class(),
        Class::InvalidParameter | Class::MissingMandatoryParameters | Class::RouteNotFound
    )
}

/// `$request->getPathInfo()`.
pub fn path_info(request: &RequestHandle) -> String {
    request
        .with_mut(Request::get_path_info)
        .map_or_default(|path| path.to_string_lossy().into_owned())
}
