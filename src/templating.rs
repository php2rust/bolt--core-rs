//! The Twig environment of a request: `config/packages/twig.yaml`, with the
//! folder and the asset packages of the theme that
//! `TwigAwareController::renderTemplate()` adds.

use std::cell::{Cell, RefCell};
#[expect(
    clippy::disallowed_types,
    reason = "the environment takes its extensions and loaders as Rc"
)]
use std::rc::Rc;
use std::sync::Arc;

use bolt_build::Declarations;
use jasny_twig_extensions::{ArrayExtension, PcreExtension, TextExtension};
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value};
use symfony_asset::version_strategy::{
    EmptyVersionStrategy, JsonManifestVersionStrategy, VersionStrategyInterface,
};
use symfony_asset::{Package, PackageInterface, Packages, PathPackage};
use symfony_http_foundation::request_object::RequestObject;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::url_helper::UrlHelper;
use symfony_http_kernel::fragment::{FragmentHandler, InlineFragmentRenderer};
use symfony_twig_bridge::app_variable::AppVariable;
use symfony_twig_bridge::extension::form_extension::{FORM_RENDERER, FormRendererRuntime};
use symfony_twig_bridge::extension::security_extension::SecurityChecker;
use symfony_twig_bridge::extension::serializer_extension::SerializerRuntime;
use symfony_twig_bridge::extension::{
    AssetExtension, CsrfExtension, CsrfRuntime, ExpressionExtension, FormExtension,
    HttpFoundationExtension, HttpKernelExtension, HttpKernelRuntime, LogoutUrlExtension,
    RoutingExtension, SecurityExtension, SerializerExtension, TranslationExtension,
    WebLinkExtension, YamlExtension,
};
use symfony_twig_bridge::form::{TwigRendererEngine, templates as form_templates};
use symfony_twig_bridge::service::thrown;
use twig::extension::Extension;
use twig::extension::string_loader::StringLoaderExtension;
use twig::interpreter::{functions, tags};
use twig::loader::{CompiledArrayLoader, CompiledEntry, TemplateLoader};
use twig::runtime::{CompiledTemplate, Context};
use twig::runtime_loader::FactoryRuntimeLoader;
use twig::{Environment, Error, ErrorKind, Source};
use twig_html_extra::HtmlExtension;
use twig_intl_extra::IntlExtension;
use twig_string_extra::StringExtension;

use crate::configuration::Config;
use crate::controller::parameter;
use crate::entity::Outcome;
use crate::extension::{Code, MakeTwig};
use crate::services::Services;
use crate::site::Site;
use crate::support::arr;
use crate::support::collection::wrap;
use crate::twig::interpreted;
use crate::{serialiser, templates, version};

/// `twig.form_themes`: the templates with the blocks of the forms.
const FORM_THEMES: [&str; 3] = [
    "form_div_layout.html.twig",
    "@bolt/form/layout.html.twig",
    "@bolt/form/fields.html.twig",
];

/// The compiled templates of a theme: the list that `bolt_build::compile()`
/// writes.
pub type Theme = &'static [CompiledEntry];

/// Where the templates and the functions of a site come from.
pub(crate) struct Sources {
    /// The templates, the most important list first.
    templates: Vec<Theme>,
    /// Make the Twig extensions that are not in Bolt.
    extensions: Vec<MakeTwig>,
}

impl Sources {
    /// The templates of the theme, then those of `own`, then those of Bolt,
    /// then those of Symfony for forms.
    pub(crate) fn new<'a>(theme: Theme, own: impl Iterator<Item = &'a Code>) -> Self {
        let own: Vec<&Code> = own.collect();
        functions::add(templates::FUNCTIONS);
        for code in &own {
            functions::add(code.functions);
        }
        tags::add(&interpreted::TAGS);
        let mut templates = vec![theme];
        // The site comes before its extensions.
        templates.extend(own.iter().rev().map(|code| code.templates));
        templates.extend([templates::TEMPLATES, form_templates::templates()]);
        Self {
            templates,
            extensions: own.iter().filter_map(|code| code.twig).collect(),
        }
    }
}

/// `Bolt\Configuration\Config` as the variable `config` of the templates.
#[derive(Debug)]
struct ConfigObject(Arc<Config>);

impl PhpObject for ConfigObject {
    fn class(&self) -> &'static str {
        "Bolt\\Configuration\\Config"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn methods(&self) -> Vec<String> {
        ["get", "getMaxUpload", "has"].map(str::to_owned).to_vec()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let path = arguments.first().map_or_default(arr::text);
        let result = match name.to_ascii_lowercase().as_str() {
            "get" => {
                let default = arguments.get(1).cloned().unwrap_or(Value::Null);
                wrap(self.0.get(&path).unwrap_or(default))
            }
            "getmaxupload" => Value::Int(self.0.max_upload()),
            "has" => Value::Bool(self.0.has(&path)),
            _ => return None,
        };
        Some(Ok(result))
    }
}

/// The packages of `setThemePackage()`. The default one is the theme.
fn packages(config: &Config, services: &Services) -> Outcome<Packages> {
    let path = |path: &str| -> Arc<dyn PackageInterface> {
        let strategy = Arc::new(EmptyVersionStrategy);
        Arc::new(PathPackage::new(path.as_bytes(), strategy, None))
    };
    let manifest = services.public_folder().join("assets/manifest.json");
    let manifest = manifest.to_string_lossy().into_owned();
    let manifest = JsonManifestVersionStrategy::new(manifest, None, false)
        .map_err(|error| Thrown::new(error.class().name(), error.to_string(), 0))?;
    let manifest: Arc<dyn VersionStrategyInterface> = Arc::new(manifest);
    let theme = path(&format!("/theme/{}", config.text("general/theme")));
    let named: [(&str, Arc<dyn PackageInterface>); 4] = [
        ("bolt", Arc::new(Package::new(manifest, None))),
        ("theme", Arc::clone(&theme)),
        ("public", path("/")),
        ("files", path("/files/")),
    ];
    let named = named.map(|(name, package)| (name.as_bytes().to_vec(), package));
    Ok(Packages::new(Some(theme), named))
}

/// The variable `app` of Symfony 6.4: its request has the method `get()`.
#[derive(Debug)]
struct App(AppVariable);

impl PhpObject for App {
    fn class(&self) -> &str {
        self.0.class()
    }

    fn properties(&self) -> PhpArray {
        self.0.properties()
    }

    fn methods(&self) -> Vec<String> {
        self.0.methods()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let result = self.0.call_method(name, arguments)?;
        if !name.eq_ignore_ascii_case("getrequest") {
            return Some(result);
        }
        Some(result.map(|request| match RequestObject::handle(&request) {
            Some(handle) => Value::new_object(OldRequest { handle, request }),
            None => request,
        }))
    }
}

/// The request with `get()`, which Symfony 8 does not have: the templates of
/// Bolt and of themes use it.
#[derive(Debug)]
struct OldRequest {
    handle: RequestHandle,
    request: Value,
}

impl OldRequest {
    fn object(&self) -> Option<&dyn PhpObject> {
        self.request.as_object().map(|object| &**object)
    }
}

impl PhpObject for OldRequest {
    /// Its own name, because Twig keeps the methods of a class.
    fn class(&self) -> &'static str {
        "Bolt\\Twig\\Request"
    }

    fn properties(&self) -> PhpArray {
        self.object().map_or_default(PhpObject::properties)
    }

    fn methods(&self) -> Vec<String> {
        let mut methods = self.object().map_or_default(PhpObject::methods);
        methods.push("get".to_owned());
        methods
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        if !name.eq_ignore_ascii_case("get") {
            return self.object()?.call_method(name, arguments);
        }
        let key = arguments.first().map_or_default(arr::text);
        let default = || arguments.get(1).cloned().unwrap_or_default();
        Some(Ok(parameter(&self.handle, &key).unwrap_or_else(default)))
    }

    fn instance_of(&self, class: &str) -> bool {
        self.object()
            .is_some_and(|object| object.instance_of(class))
    }
}

/// The variable `app`.
fn app(services: &Services) -> App {
    let app = AppVariable::new();
    app.set_request_stack(services.requests().clone());
    app.set_token_storage(services.tokens().clone());
    app.set_environment("prod");
    app.set_debug(false);
    App(app)
}

/// Makes the environment for the current request.
#[expect(clippy::disallowed_types, reason = "see the import")]
pub(crate) fn environment(
    site: &Site,
    services: &Arc<Services>,
    sources: &Sources,
) -> Outcome<Rc<Environment>> {
    let checker = SecurityChecker::with_user_checker(Arc::clone(&services.access().checker) as _);
    let translator = services.shared_translator();
    let mut extensions: Vec<Rc<dyn Extension>> = vec![
        Rc::new(AssetExtension::new(Arc::new(packages(
            site.config(),
            services,
        )?))),
        Rc::new(CsrfExtension),
        Rc::new(FormExtension::new(Some(Arc::clone(&translator)))),
        Rc::new(HtmlExtension::new(None)),
        Rc::new(HttpFoundationExtension::new(UrlHelper::new(
            services.requests().clone(),
            None,
        ))),
        Rc::new(HttpKernelExtension),
        Rc::new(IntlExtension::new()),
        Rc::new(RoutingExtension::new(Box::new(
            services.urls().for_templates(),
        ))),
        Rc::new(SecurityExtension::new(Some(checker), None)),
        Rc::new(StringExtension::new()),
        Rc::new(StringLoaderExtension),
        Rc::new(TranslationExtension::new(Some(translator))),
        Rc::new(WebLinkExtension::new(services.requests().clone())),
        Rc::new(ExpressionExtension),
        Rc::new(LogoutUrlExtension::new(Arc::clone(services.logout_urls()))),
        Rc::new(SerializerExtension),
        Rc::new(YamlExtension),
        Rc::new(ArrayExtension),
        Rc::new(PcreExtension),
        Rc::new(TextExtension),
        Rc::new(Declarations),
    ];
    extensions.extend(sources.extensions.iter().map(|make| make()));
    let make = || -> Result<Environment, Error> {
        let environment = Environment::with_options(extensions, bolt_build::options())?;
        environment.set_loader(Rc::new(TemplateSet::new(&sources.templates)));
        environment.add_global("app", Value::new_object(app(services)))?;
        let config = ConfigObject(Arc::clone(site.config()));
        environment.add_global("config", Value::new_object(config))?;
        environment.add_global("defaultLocale", site.default_locale().into())?;
        for (name, value) in [
            ("VERSION", version::VERSION),
            ("CODENAME", version::CODENAME),
        ] {
            let name = format!("Bolt\\Version::{name}");
            let mut options = environment.core_options_mut();
            options.constants.push((name.into_bytes(), value.into()));
        }
        Ok(environment)
    };
    let environment = make().map_err(|error| thrown(&error))?;
    if let Some(kernel) = services.kernel() {
        let renderer = Arc::new(InlineFragmentRenderer::new(kernel, None));
        let handler = FragmentHandler::new(services.requests().clone(), vec![renderer], false);
        let handler = Arc::new(handler);
        let loader = FactoryRuntimeLoader::default().with(HttpKernelRuntime::CLASS, move || {
            Ok(Rc::new(HttpKernelRuntime::new(Arc::clone(&handler), None)))
        });
        environment.add_runtime_loader(Rc::new(loader));
    }
    let environment = Rc::new(environment);
    add_forms(&environment, services);
    Ok(environment)
}

/// The renderer of the forms, and the function `csrf_token()`.
#[expect(clippy::disallowed_types, reason = "see the import")]
fn add_forms(environment: &Rc<Environment>, services: &Services) {
    let csrf = Arc::clone(services.csrf());
    let manager = Arc::clone(&csrf);
    let owner = Rc::downgrade(environment);
    let loader = FactoryRuntimeLoader::default()
        .with(SerializerRuntime::CLASS, || {
            let runtime = SerializerRuntime::new(serialiser::component()?);
            let runtime = runtime.ok_or_else(|| Error::logic("There is no serializer."))?;
            Ok(Rc::new(runtime))
        })
        .with(CsrfRuntime::CLASS, move || {
            Ok(Rc::new(CsrfRuntime::new(Arc::clone(&csrf))))
        })
        .with(FORM_RENDERER, move || {
            let environment = owner
                .upgrade()
                .ok_or_else(|| Error::logic("The page has ended."))?;
            let themes = FORM_THEMES.map(Value::from).to_vec();
            let engine = TwigRendererEngine::new(themes, &environment);
            let manager = Some(Arc::clone(&manager));
            let renderer = FormRendererRuntime::with_csrf_token_manager(engine, manager);
            Ok(Rc::new(renderer))
        });
    environment.add_runtime_loader(Rc::new(loader));
}

#[expect(clippy::disallowed_types, reason = "see the import")]
mod current {
    use super::{Environment, Rc, RefCell};

    thread_local! {
        static CURRENT: RefCell<Option<Rc<Environment>>> = const { RefCell::new(None) };
    }

    /// Sets the environment of the request that this thread handles.
    pub fn set(environment: Option<Rc<Environment>>) {
        CURRENT.with(|current| current.replace(environment));
    }

    /// The environment of the request.
    pub fn get() -> Option<Rc<Environment>> {
        CURRENT.with(|current| current.borrow().clone())
    }
}

pub use current::{get, set};

/// Why a template gave no page.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// `LoaderError`: there is no such template.
    #[error("{0}")]
    NotFound(Thrown),
    /// Another error.
    #[error("{0}")]
    Other(Thrown),
}

impl From<RenderError> for Thrown {
    fn from(error: RenderError) -> Self {
        match error {
            RenderError::NotFound(thrown) | RenderError::Other(thrown) => thrown,
        }
    }
}

/// Renders the first template of the list that the site has.
pub fn render(names: &[String], context: Context) -> Result<Vec<u8>, RenderError> {
    let Some(environment) = get() else {
        let message = "There is no Twig environment";
        return Err(RenderError::Other(Thrown::new(
            "LogicException",
            message,
            0,
        )));
    };
    let names = PhpArray::list(names.iter().map(|name| Value::from(name.as_str())));
    let page = environment
        .resolve_template(&names)
        .and_then(|template| template.render(&environment, context));
    page.map_err(|error| {
        let thrown = thrown(&error);
        if thrown.class == "Twig\\Error\\LoaderError" {
            RenderError::NotFound(thrown)
        } else {
            RenderError::Other(thrown)
        }
    })
}

/// Renders the Twig code in the value of a field, with its record as the
/// variable `record`. As in PHP, a text with an error in its syntax and a text
/// that asks for a template that is not there stay as they are; another error
/// is an error of the page. Outside a request there are no templates, so the
/// text stays too.
pub fn render_text(text: String, record: Value) -> Outcome<String> {
    let Some(environment) = get() else {
        return Ok(text);
    };
    let _level = TextLevel::enter()?;
    let variables = Context::from_iter([("record", record)]);
    let rendered = environment
        .create_template(text.as_bytes(), None)
        .and_then(|template| template.render(&environment, variables));
    match rendered {
        Ok(rendered) => Ok(String::from_utf8_lossy(&rendered).into_owned()),
        Err(error) if matches!(error.kind(), ErrorKind::Loader | ErrorKind::Syntax) => Ok(text),
        Err(error) => {
            let error = thrown(&error);
            // One message, not one in another for each level.
            Err(if error.to_string().contains(SHOWS_ITSELF) {
                shows_itself()
            } else {
                error
            })
        }
    }
}

/// How many texts with Twig code can show each other. A text that shows
/// itself has no end: PHP stops only its page, at `memory_limit`, but the
/// memory of this program is that of all pages.
const MAX_TEXT_LEVELS: usize = 100;

const SHOWS_ITSELF: &str = "A field with Twig code shows itself.";

fn shows_itself() -> Thrown {
    Thrown::new("LogicException", SHOWS_ITSELF, 0)
}

thread_local! {
    static TEXT_LEVELS: Cell<usize> = const { Cell::new(0) };
}

/// A text in which this thread renders Twig code, until it is dropped.
struct TextLevel;

impl TextLevel {
    fn enter() -> Result<Self, Thrown> {
        if TEXT_LEVELS.get() >= MAX_TEXT_LEVELS {
            return Err(shows_itself());
        }
        TEXT_LEVELS.set(TEXT_LEVELS.get() + 1);
        Ok(Self)
    }
}

impl Drop for TextLevel {
    fn drop(&mut self) {
        TEXT_LEVELS.set(TEXT_LEVELS.get() - 1);
    }
}

/// Lists of templates, the most important one first.
struct TemplateSet(Vec<CompiledArrayLoader>);

impl TemplateSet {
    fn new(lists: &[Theme]) -> Self {
        let loaders = lists
            .iter()
            .map(|&templates| CompiledArrayLoader { templates });
        Self(loaders.collect())
    }

    /// The list that has the template.
    fn set(&self, name: &[u8]) -> &CompiledArrayLoader {
        const NONE: &CompiledArrayLoader = &CompiledArrayLoader { templates: &[] };
        self.0.iter().find(|set| set.exists(name)).unwrap_or(NONE)
    }
}

impl TemplateLoader for TemplateSet {
    fn compiled(
        &self,
        name: &[u8],
        index: Option<i64>,
    ) -> Result<&'static dyn CompiledTemplate, Error> {
        self.set(name).compiled(name, index)
    }

    fn source_context(&self, name: &[u8]) -> Result<Source, Error> {
        self.set(name).source_context(name)
    }
}
