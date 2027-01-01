//! The routes of a site: `config/routes.yaml` of `bolt/project`, with the
//! parameters that `src/Kernel.php` makes from the content types.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use php2rs_compatibility_tools::value::{Handle, PhpArray, PhpString, Thrown, Value};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::router_listener::RequestMatcherInterface;
use symfony_routing::compiled_url_generator::{
    CompiledRoutes as GeneratorRoutes, CompiledUrlGenerator,
};
use symfony_routing::compiled_url_generator_dumper::CompiledUrlGeneratorDumper;
use symfony_routing::compiled_url_matcher::CompiledRoutes as MatcherRoutes;
use symfony_routing::compiled_url_matcher_dumper::CompiledUrlMatcherDumper;
use symfony_routing::exception::{Class, Error};
use symfony_routing::redirectable_compiled_url_matcher::RedirectableCompiledUrlMatcher;
use symfony_routing::request_context::{RequestContext, RequestContextAwareInterface};
use symfony_routing::route::{Arguments, Route};
use symfony_routing::route_collection::RouteCollection;
use symfony_routing::url_generator::{ReferenceType, UrlGeneratorInterface};
use symfony_yaml::Flags;

use crate::api;
use crate::configuration::Config;
use crate::extension::Code;
use crate::support::arr;

/// The routes that the controllers of Bolt have in their attributes.
const FRONTEND: &str = include_str!("../config/routes/frontend.yaml");
const BACKEND: &str = include_str!("../config/routes/backend.yaml");
const ASYNC: &str = include_str!("../config/routes/async.yaml");
const API: &str = include_str!("../config/routes/api_platform.yaml");
const API_ENTRY: &str = include_str!("../config/routes/api.yaml");
const TRANSLATION: &str = include_str!("../config/routes/translation.yaml");
/// The extensions `bolt/article` and `bolt/redactor`.
const RICH_TEXT: &str = include_str!("../config/routes/rich_text.yaml");
const IMAGES: &str = include_str!("../config/routes/images.yaml");

/// The parameters in the definitions of routes, such as `%app_locales%`.
#[derive(Clone, Debug)]
pub struct Parameters(Vec<(&'static str, String)>);

impl Parameters {
    /// The parameters for the content types and taxonomies of a site.
    pub fn new(config: &Config, locales: &str) -> Self {
        let slugs = |section: &str| {
            let types = config.get(section).as_ref().map_or_default(arr::cast);
            let types: Vec<PhpArray> = types.values().map(arr::cast).collect();
            let mut slugs = Vec::new();
            for name in ["slug", "singular_slug"] {
                for definition in &types {
                    let slug = arr::text_of(definition, name);
                    if !slug.is_empty() && !slugs.contains(&slug) {
                        slugs.push(slug);
                    }
                }
            }
            slugs.join("|")
        };
        Self(vec![
            ("%app_locales%", locales.to_owned()),
            ("%bolt.requirement.contenttypes%", slugs("contenttypes")),
            ("%bolt.requirement.taxonomies%", slugs("taxonomies")),
        ])
    }

    fn resolve(&self, value: &Value) -> Value {
        let mut text = arr::text(value);
        for (name, replacement) in &self.0 {
            text = text.replace(name, replacement);
        }
        text.into()
    }
}

/// The names that the definition of a route can have.
const KEYS: [&str; 8] = [
    "path",
    "controller",
    "defaults",
    "requirements",
    "methods",
    "host",
    "schemes",
    "options",
];

/// An error in the definition of a route.
fn invalid(message: String) -> Error {
    Error::new(Class::InvalidArgument, message)
}

/// One route, as `YamlFileLoader` reads it.
fn route(name: &str, definition: &PhpArray, parameters: &Parameters) -> Result<Route, Error> {
    for (key, _) in definition {
        let key = arr::key_text(key);
        if !KEYS.contains(&key.as_str()) {
            let message = format!("The route \"{name}\" has the unsupported key \"{key}\".");
            return Err(invalid(message));
        }
    }
    let path = arr::text_of(definition, "path");
    if path.is_empty() {
        let message = format!("You must define a \"path\" for the route \"{name}\".");
        return Err(invalid(message));
    }
    // A text is the same as a list with one entry.
    let part = |name| arr::isset(definition, name).map_or_default(arr::cast);
    let texts = |name| part(name).values().map(arr::text).collect::<Vec<_>>();
    let mut defaults = part("defaults");
    if let Some(controller) = arr::isset(definition, "controller") {
        defaults.insert("_controller", controller.clone());
    }
    let mut requirements = PhpArray::new();
    for (name, requirement) in &part("requirements") {
        requirements.insert(name.clone(), parameters.resolve(requirement));
    }
    let arguments = Arguments {
        defaults,
        requirements,
        options: part("options"),
        ..Arguments::default()
    };
    let mut route = Route::with(path, arguments)?;
    route.set_methods(texts("methods"));
    route.set_schemes(texts("schemes"));
    if let Some(host) = arr::isset(definition, "host") {
        route.set_host(arr::text(host))?;
    }
    Ok(route)
}

/// The routes of a file.
fn read(yaml: &str, parameters: &Parameters) -> Result<RouteCollection, Error> {
    let definitions = symfony_yaml::parse(yaml.as_bytes(), Flags::default())
        .map_err(|error| invalid(error.to_string()))?;
    let mut routes = RouteCollection::new();
    for (name, definition) in &arr::cast(&definitions) {
        let name = arr::key_text(name);
        let route = route(&name, &arr::cast(definition), parameters)?;
        routes.add(name, route, 0);
    }
    Ok(routes)
}

/// All routes, in the order in which a request is compared with them.
/// `backend` is the setting `bolt.backend_url`, and `own` has the code of the
/// extensions and then that of the site.
pub fn routes(
    parameters: &Parameters,
    backend: &str,
    own: &[&Code],
) -> Result<RouteCollection, Error> {
    let mut all = RouteCollection::new();
    let in_async = || format!("{backend}/async");
    let bolt = [
        (API, api::PREFIX.to_owned()),
        (API_ENTRY, backend.to_owned()),
        (BACKEND, backend.to_owned()),
        (ASYNC, in_async()),
        (RICH_TEXT, in_async()),
        (IMAGES, String::new()),
        (TRANSLATION, backend.to_owned()),
    ];
    let without_prefix = |yaml| (yaml, String::new());
    let first = own.iter().map(|code| without_prefix(code.routes));
    let last = own.iter().map(|code| without_prefix(code.last_routes));
    let files = bolt.into_iter().chain(first);
    let files = files.chain([without_prefix(FRONTEND)]).chain(last);
    for (yaml, prefix) in files {
        let mut routes = read(yaml, parameters)?;
        if !prefix.is_empty() {
            routes.add_prefix(prefix.as_bytes(), &PhpArray::new(), &PhpArray::new())?;
        }
        all.add_collection(routes);
    }
    Ok(all)
}

/// Which form of address a link has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Only the path.
    Path,
    /// The path with the name of the site.
    Address,
}

/// The routes of a site, ready for all its requests.
#[derive(Clone)]
pub struct Table {
    generator: GeneratorRoutes,
    matcher: MatcherRoutes,
    /// The names of the routes, with their variables.
    variables: Arc<[(String, PhpArray)]>,
    default_locale: String,
}

impl fmt::Debug for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Table")
            .field("routes", &self.variables.len())
            .finish_non_exhaustive()
    }
}

impl Table {
    /// Compiles the routes.
    pub fn new(routes: &RouteCollection, default_locale: &str) -> Result<Self, Error> {
        let mut variables = Vec::new();
        for (name, route) in routes.all() {
            let compiled = route.clone().compile()?.variables().clone();
            variables.push((name.to_string_lossy().into_owned(), compiled));
        }
        Ok(Self {
            generator: CompiledUrlGeneratorDumper::new(routes.clone()).compiled()?,
            matcher: CompiledUrlMatcherDumper::new(routes.clone()).get_compiled_routes()?,
            variables: variables.into(),
            default_locale: default_locale.to_owned(),
        })
    }

    /// The addresses for the site in `context`, which the router fills for
    /// each request.
    pub fn urls(&self, context: Handle<RequestContext>) -> Urls {
        let locale = Some(PhpString::from(self.default_locale.as_str()));
        let routes = self.generator.clone();
        let generator = CompiledUrlGenerator::new(routes, RequestContext::default(), None, locale);
        Urls {
            generator: Arc::new(Mutex::new(generator)),
            context,
            variables: Arc::clone(&self.variables),
        }
    }

    /// Finds the routes of requests.
    pub fn matcher(&self, context: Handle<RequestContext>) -> RouteMatcher {
        RouteMatcher {
            routes: self.matcher.clone(),
            context,
        }
    }
}

/// `Router::matchRequest()`: a path without its last slash, or with one more,
/// is a redirect to the right path.
#[derive(Clone, Debug)]
pub struct RouteMatcher {
    routes: MatcherRoutes,
    context: Handle<RequestContext>,
}

impl RouteMatcher {
    fn matcher(&self) -> RedirectableCompiledUrlMatcher {
        let context = self.context.with(Clone::clone);
        RedirectableCompiledUrlMatcher::new(self.routes.clone(), context)
    }

    /// The parameters of the route for a request.
    pub fn find(&self, request: &mut Request) -> Result<PhpArray, Throwable> {
        let found = self.matcher().match_request(request);
        found.map_err(|error| Arc::new(error) as Throwable)
    }

    /// The parameters of the route for a path.
    pub fn find_path(&self, path: &[u8]) -> Result<PhpArray, Throwable> {
        let found = self.matcher().match_path(path);
        found.map_err(|error| Arc::new(error) as Throwable)
    }

    /// `http` or `https`, as the current request has it.
    pub fn scheme(&self) -> PhpString {
        self.context.with(|context| context.scheme().clone())
    }
}

impl RequestContextAwareInterface for RouteMatcher {
    fn get_context(&self) -> Handle<RequestContext> {
        self.context.clone()
    }
}

impl RequestMatcherInterface for RouteMatcher {
    fn match_request(&self, request: &RequestHandle) -> Result<PhpArray, Throwable> {
        request.with_mut(|request| self.find(request))
    }

    fn get_context(&self) -> Option<Handle<RequestContext>> {
        Some(self.context.clone())
    }
}

/// Makes the addresses of the routes for one request.
#[derive(Clone)]
pub struct Urls {
    generator: Arc<Mutex<CompiledUrlGenerator>>,
    context: Handle<RequestContext>,
    variables: Arc<[(String, PhpArray)]>,
}

impl fmt::Debug for Urls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Urls")
            .field("routes", &self.variables.len())
            .finish_non_exhaustive()
    }
}

impl Urls {
    /// Whether there is a route with this name.
    pub fn has(&self, name: &str) -> bool {
        self.variables(name).is_some()
    }

    fn variables(&self, name: &str) -> Option<&PhpArray> {
        let found = self.variables.iter().find(|(route, _)| route == name);
        found.map(|(_, variables)| variables)
    }

    /// Whether the path of a route has this variable.
    pub fn has_variable(&self, name: &str, variable: &str) -> bool {
        self.variables(name)
            .is_some_and(|held| held.values().any(|value| arr::text(value) == variable))
    }

    /// `UrlGeneratorInterface::generate()`.
    pub fn generate(
        &self,
        name: &str,
        parameters: PhpArray,
        target: Target,
    ) -> Result<String, Error> {
        let kind = match target {
            Target::Path => ReferenceType::AbsolutePath,
            Target::Address => ReferenceType::AbsoluteUrl,
        };
        self.address(name.as_bytes(), parameters, kind)
            .map(|url| url.to_string_lossy().into_owned())
    }

    /// The same, with all forms of an address.
    pub fn address(
        &self,
        name: &[u8],
        parameters: PhpArray,
        kind: ReferenceType,
    ) -> Result<PhpString, Error> {
        let context = self.context.with(Clone::clone);
        let mut generator = self
            .generator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        generator.set_context(context);
        generator.generate(name, parameters, kind)
    }

    /// The path of the front controller, before the path of a route.
    pub fn base_url(&self) -> PhpString {
        self.context.with(|context| context.base_url().clone())
    }

    /// Changes the path of the front controller.
    pub fn set_base_url(&self, base_url: &[u8]) {
        self.context.with_mut(|context| {
            context.set_base_url(base_url);
        });
    }

    /// The addresses for the functions `path()` and `url()` of templates.
    pub fn for_templates(&self) -> TemplateUrls {
        TemplateUrls {
            context: self.context.with(Clone::clone),
            urls: self.clone(),
        }
    }
}

/// The [`Urls`] as the routing extension of Twig takes them.
#[derive(Debug)]
pub struct TemplateUrls {
    urls: Urls,
    context: RequestContext,
}

impl UrlGeneratorInterface for TemplateUrls {
    fn generate(
        &self,
        name: &[u8],
        parameters: PhpArray,
        reference_type: ReferenceType,
    ) -> Result<PhpString, Error> {
        self.urls.address(name, parameters, reference_type)
    }

    fn set_context(&mut self, context: RequestContext) {
        self.context = context.clone();
        self.urls.context.with_mut(|held| *held = context);
    }

    fn context(&self) -> &RequestContext {
        &self.context
    }
}

/// The error as a PHP exception.
pub fn thrown(error: &Error) -> Thrown {
    Thrown::new(error.class().name(), error.message().clone(), 0)
}
