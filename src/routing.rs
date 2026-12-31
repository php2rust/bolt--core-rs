//! The routes of a site: `config/routes.yaml` of `bolt/project`, with the
//! parameters that `src/Kernel.php` makes from the content types.

use std::fmt;

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use symfony_routing::compiled_url_generator::CompiledUrlGenerator;
use symfony_routing::compiled_url_generator_dumper::CompiledUrlGeneratorDumper;
use symfony_routing::exception::{Class, Error};
use symfony_routing::request_context::RequestContext;
use symfony_routing::route::{Arguments, Route};
use symfony_routing::route_collection::RouteCollection;
use symfony_routing::url_generator::{ReferenceType, UrlGeneratorInterface};
use symfony_yaml::Flags;

use crate::configuration::Config;
use crate::support::arr;

/// The routes that the controllers of Bolt have in their attributes.
const FRONTEND: &str = include_str!("../config/routes/frontend.yaml");
const BACKEND: &str = include_str!("../config/routes/backend.yaml");
const ASYNC: &str = include_str!("../config/routes/async.yaml");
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

/// The routes of a file.
fn read(yaml: &str, parameters: &Parameters) -> Result<RouteCollection, Error> {
    let definitions = symfony_yaml::parse(yaml.as_bytes(), Flags::default())
        .map_err(|error| Error::new(Class::InvalidArgument, error.to_string()))?;
    let mut routes = RouteCollection::new();
    for (name, definition) in &arr::cast(&definitions) {
        let definition = arr::cast(definition);
        let part = |name| arr::isset(&definition, name).map_or_default(arr::cast);
        let mut requirements = PhpArray::new();
        for (name, requirement) in &part("requirements") {
            requirements.insert(name.clone(), parameters.resolve(requirement));
        }
        let methods = part("methods").values().map(arr::text).collect::<Vec<_>>();
        let mut route = Route::with(
            arr::text_of(&definition, "path"),
            Arguments {
                defaults: part("defaults"),
                requirements,
                ..Arguments::default()
            },
        )?;
        route.set_methods(methods);
        routes.add(arr::key_text(name), route, 0);
    }
    Ok(routes)
}

/// All routes, in the order in which a request is compared with them.
/// `backend` is the setting `bolt.backend_url`.
pub fn routes(parameters: &Parameters, backend: &str) -> Result<RouteCollection, Error> {
    let mut all = RouteCollection::new();
    for (yaml, prefix) in [
        (BACKEND, backend.to_owned()),
        (ASYNC, format!("{backend}/async")),
        (IMAGES, String::new()),
        (FRONTEND, String::new()),
    ] {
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

/// Makes the addresses of the routes for one request.
pub struct Urls {
    generator: CompiledUrlGenerator,
    /// The names of the routes, with their variables.
    routes: Vec<(String, PhpArray)>,
}

impl fmt::Debug for Urls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Urls")
            .field("routes", &self.routes.len())
            .finish_non_exhaustive()
    }
}

impl Urls {
    /// The addresses for the site that `context` describes.
    pub fn new(
        routes: &RouteCollection,
        context: RequestContext,
        default_locale: &str,
    ) -> Result<Self, Error> {
        let mut variables = Vec::new();
        for (name, route) in routes.all() {
            let compiled = route.clone().compile()?.variables().clone();
            variables.push((name.to_string_lossy().into_owned(), compiled));
        }
        let compiled = CompiledUrlGeneratorDumper::new(routes.clone()).compiled()?;
        let locale = Some(PhpString::from(default_locale));
        Ok(Self {
            generator: CompiledUrlGenerator::new(compiled, context, None, locale),
            routes: variables,
        })
    }

    /// Whether there is a route with this name.
    pub fn has(&self, name: &str) -> bool {
        self.variables(name).is_some()
    }

    fn variables(&self, name: &str) -> Option<&PhpArray> {
        let found = self.routes.iter().find(|(route, _)| route == name);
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
        self.generator
            .generate(name.as_bytes(), parameters, kind)
            .map(|url| url.to_string_lossy().into_owned())
    }
}

/// The error as a PHP exception.
pub fn thrown(error: &Error) -> Thrown {
    Thrown::new(error.class().name(), error.message().clone(), 0)
}
