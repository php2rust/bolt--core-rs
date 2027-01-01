//! The program of a site: `src/Kernel.php`, with the parts of Symfony that
//! the packages of `config/packages` set up.

use std::cell::RefCell;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::SystemTime;

use php2rs_compatibility_tools::value::{Handle, PhpArray, Thrown, Value, ops};
use symfony_console::command::command::Command;
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::{RequestHandle, RequestStack};
use symfony_http_kernel::argument_resolver::ArgumentResolver;
use symfony_http_kernel::controller::ResponseHandle;
use symfony_http_kernel::controller_resolver::{ClassRegistry, ControllerResolver};
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::http_kernel::{HttpKernel, HttpKernelInterface, KernelRef, Options};
use symfony_routing::request_context::RequestContext;
use symfony_runtime::http_kernel_runner::RunnableKernel;
use symfony_translation_contracts::TranslatorInterface;

use crate::configuration::{Config, SiteOptions, environment};
use crate::controller;
use crate::doctrine::{self, Caches, Manager};
use crate::entity::Outcome;
use crate::entity::field::kind;
use crate::extension::{AddListeners, Code, Extension};
use crate::routing::{self, Parameters, Table};
use crate::security::SecurityOptions;
use crate::services::{Services, Shared};
use crate::site::{Guard, Site};
use crate::support::arr;
use crate::templating::{self, Sources, Theme};
use crate::translations::files::Folder;
use crate::translations::{self, RequestTranslator};

mod headers;
mod listeners;

/// The folder of the caches in the folder of the site.
const CACHE: &str = "var/cache/prod";

/// What a site gives to make its program.
#[derive(Clone)]
pub struct Settings {
    /// The folders, the locales and the environment.
    pub options: SiteOptions,
    /// The templates of the theme.
    pub theme: Theme,
    /// `bolt.table_prefix`: the start of the names of the tables.
    pub table_prefix: String,
    /// `bolt.backend_url`: the path of the control panel.
    pub backend_url: String,
    /// `bolt.remember_lifetime`: for how many seconds a browser can remember
    /// a user that signed in.
    pub remember_lifetime: i64,
    /// The extensions of the site.
    pub extensions: Vec<Extension>,
    /// The own code of the site, `src` of PHP.
    pub code: Code,
}

impl Settings {
    /// The code of the extensions, and then that of the site.
    fn codes(&self) -> impl Iterator<Item = &Code> {
        let extensions = self.extensions.iter().map(|extension| &extension.code);
        extensions.chain([&self.code])
    }

    /// The names of the entities that are not in Bolt.
    fn entities(&self) -> Vec<String> {
        let declare = self.codes().filter_map(|code| code.entities);
        declare.flat_map(|declare| declare()).collect()
    }
}

/// What the files of the configuration say.
struct Loaded {
    config: Arc<Config>,
    routes: Table,
    translator: Arc<dyn TranslatorInterface>,
    /// The state of the files with the translations of the site.
    translated: Vec<(PathBuf, u64, Option<SystemTime>)>,
}

impl Loaded {
    fn new(settings: &Settings) -> Outcome<Self> {
        let options = &settings.options;
        let config = Config::load(options)
            .map_err(|error| thrown("Bolt\\Exception\\ConfigurationException", &error))?;
        let parameters = Parameters::new(&config, &options.locales);
        let own: Vec<&Code> = settings.codes().collect();
        let routes = routing::routes(&parameters, &settings.backend_url, &own)
            .and_then(|routes| Table::new(&routes, &options.default_locale))
            .map_err(|error| routing::thrown(&error))?;
        let folder = Folder::of(&options.project);
        let translated = folder.state();
        let translator = translations::translator(&folder, &options.default_locale)?;
        Ok(Self {
            config: Arc::new(config),
            routes,
            translator: Arc::new(translator),
            translated,
        })
    }
}

/// A site that can answer requests.
#[derive(Clone)]
pub struct Application {
    settings: Settings,
    loaded: Arc<RwLock<Arc<Loaded>>>,
    classes: Arc<ClassRegistry>,
    sources: Arc<Sources>,
    caches: Caches,
}

impl fmt::Debug for Application {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Application")
            .field("options", &self.settings.options)
            .finish_non_exhaustive()
    }
}

fn thrown(class: &str, error: &dyn std::error::Error) -> Thrown {
    Thrown::new(class.to_owned(), error.to_string(), 0)
}

impl Application {
    /// Reads the configuration, and makes what all requests share.
    pub fn new(settings: Settings) -> Outcome<Self> {
        // The entities are declared later, with all types of fields.
        let fields = settings.codes().filter_map(|code| code.fields);
        fields.flat_map(|make| make()).for_each(kind::register);
        let loaded = Loaded::new(&settings)?;
        let mut classes = ClassRegistry::new();
        let declare = settings.codes().filter_map(|code| code.controllers);
        for declare in std::iter::once(controller::declare as fn(&mut _) -> _).chain(declare) {
            declare(&mut classes).map_err(|error| thrown("LogicException", &error))?;
        }
        Ok(Self {
            loaded: Arc::new(RwLock::new(Arc::new(loaded))),
            classes: Arc::new(classes),
            sources: Arc::new(Sources::new(settings.theme, settings.codes())),
            caches: Caches::default(),
            settings,
        })
    }

    /// The configuration, which is read again when one of its files is
    /// different.
    fn loaded(&self) -> Outcome<Arc<Loaded>> {
        let held = Arc::clone(&self.loaded.read().unwrap_or_else(PoisonError::into_inner));
        let translations = Folder::of(&self.settings.options.project);
        if !held.config.is_outdated() && held.translated == translations.state() {
            return Ok(held);
        }
        let loaded = Arc::new(Loaded::new(&self.settings)?);
        *self.loaded.write().unwrap_or_else(PoisonError::into_inner) = Arc::clone(&loaded);
        Ok(loaded)
    }

    /// The folder of the site.
    pub fn project_folder(&self) -> &Path {
        &self.settings.options.project
    }

    /// The folder of the caches.
    pub fn cache_folder(&self) -> PathBuf {
        self.project_folder().join(CACHE)
    }

    /// The transport of the mails: `MAILER_DSN`.
    pub fn mailer(&self) -> String {
        self.variable("MAILER_DSN")
    }

    /// The extensions of the site.
    pub fn extensions(&self) -> &[Extension] {
        &self.settings.extensions
    }

    /// The own commands of the extensions and of the site.
    pub(crate) fn commands(&self) -> symfony_console::exception::Result<Vec<Command>> {
        let make = self.settings.codes().filter_map(|code| code.commands);
        let commands = make.map(|make| make(self)).collect::<Result<Vec<_>, _>>();
        Ok(commands?.into_iter().flatten().collect())
    }

    /// The folder with the files that visitors can read.
    pub fn public_folder(&self) -> PathBuf {
        let options = &self.settings.options;
        options.project.join(&options.public_folder)
    }

    /// `general/accept_upload_size`: the largest file that a user can send, in
    /// bytes.
    pub fn max_upload(&self) -> Outcome<u64> {
        let size = self.loaded()?.config.max_upload();
        Ok(u64::try_from(size).unwrap_or_default())
    }

    pub(crate) fn variable(&self, name: &str) -> String {
        let environment = &self.settings.options.environment;
        environment.get(name).cloned().unwrap_or_default()
    }

    /// The kernel for one request, with a new connection to the database.
    pub fn kernel(&self) -> Outcome<Arc<Kernel>> {
        self.kernel_with(self.manager()?)
    }

    /// The entity manager for a new connection to the database of
    /// `DATABASE_URL`.
    pub fn manager(&self) -> Outcome<Arc<Manager>> {
        let url = self.variable("DATABASE_URL");
        let url = environment::resolve(&url, &self.settings.options.project);
        let connection = doctrine::connect(&url)?;
        let (prefix, entities) = (&self.settings.table_prefix, self.settings.entities());
        let manager = doctrine::manager(connection, prefix, entities, &self.caches)?;
        Ok(Arc::new(manager))
    }

    /// The kernel for one request, with this entity manager.
    pub fn kernel_with(&self, manager: Arc<Manager>) -> Outcome<Arc<Kernel>> {
        let loaded = self.loaded()?;
        let requests = RequestStack::default();
        let context = Handle::new(RequestContext::default());
        let options = &self.settings.options;
        let translator = RequestTranslator::new(Arc::clone(&loaded.translator), requests.clone());
        let cache = options.project.join(CACHE);
        let shared = Shared {
            translator: Arc::new(translator),
            translations: Folder::of(&options.project),
            locales: options.locales.split('|').map(str::to_owned).collect(),
            public_folder: self.public_folder(),
            cache_folder: cache.clone(),
            backend_url: self.settings.backend_url.clone(),
            secret: self.variable("APP_SECRET"),
            mailer: self.variable("MAILER_DSN"),
            extensions: self.settings.extensions.clone(),
            config: Arc::clone(&loaded.config),
            remember_lifetime: self.settings.remember_lifetime,
        };
        let security = SecurityOptions {
            backend_url: self.settings.backend_url.clone(),
            locales: options.locales.clone(),
            cache_folder: cache.join("pools/app").to_string_lossy().into_owned(),
        };
        let urls = loaded.routes.urls(context.clone());
        let services = Services::new(shared, manager, requests.clone(), urls);
        let services = Arc::new(services);
        let dispatcher = Arc::new(EventDispatcher::new());
        services.set_dispatcher(&dispatcher);
        let own: Vec<AddListeners> = self
            .settings
            .codes()
            .filter_map(|code| code.listeners)
            .collect();
        let parts = listeners::Parts {
            services: &services,
            matcher: loaded.routes.matcher(context.clone()),
            context,
            classes: &self.classes,
            default_locale: &options.default_locale,
            table_prefix: &self.settings.table_prefix,
            security: &security,
            own: &own,
        };
        listeners::register(&dispatcher, &parts)?;
        let resolver = ControllerResolver::new(Arc::clone(&self.classes), None);
        let http_kernel = HttpKernel::new(
            dispatcher,
            Arc::new(resolver),
            Options {
                request_stack: Some(requests),
                argument_resolver: Arc::new(ArgumentResolver::default()),
                handle_all_throwables: true,
            },
        );
        services.set_kernel(&(Arc::clone(&http_kernel) as KernelRef));
        Ok(Arc::new(Kernel {
            site: Site::new(Arc::clone(&loaded.config), &options.default_locale, "")
                .with_services(Arc::clone(&services)),
            services,
            sources: Arc::clone(&self.sources),
            inner: http_kernel,
        }))
    }
}

thread_local! {
    /// The site of a request that ended with an error, until [`shut_down`].
    static KEPT: RefCell<Option<Guard>> = const { RefCell::new(None) };
}

/// Forgets the site of a request that ended with an error. The thread has to
/// do this before it ends.
pub fn shut_down() {
    if let Some(guard) = KEPT.take() {
        drop(guard);
        templating::set(None);
    }
}

/// Answers one request.
pub struct Kernel {
    inner: Arc<HttpKernel>,
    services: Arc<Services>,
    site: Site,
    sources: Arc<Sources>,
}

impl fmt::Debug for Kernel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kernel")
            .field("site", &self.site)
            .finish_non_exhaustive()
    }
}

impl HttpKernelInterface for Kernel {
    fn handle(
        &self,
        request: &RequestHandle,
        request_type: i64,
        catch: bool,
    ) -> Result<ResponseHandle, Throwable> {
        shut_down();
        let guard = self.enter(request).map_err(controller::throwable)?;
        let response = self.inner.handle(request, request_type, catch);
        if response.is_ok() {
            drop(guard);
            templating::set(None);
        } else {
            // `terminateWithException()` can still make a page.
            KEPT.set(Some(guard));
        }
        response
    }
}

impl Kernel {
    /// `FileExtrasTrait::getHost()`: the address of a request, with the host
    /// name of the setting `general/canonical`.
    fn host_url(&self, request: &RequestHandle) -> String {
        let own = request
            .with_mut(Request::get_scheme_and_http_host)
            .map_or_default(|host| host.to_string_lossy().into_owned());
        let canonical = self.site.config().text("general/canonical");
        // The setting can be without a scheme.
        let address = canonical.rsplit("://").next().unwrap_or_default();
        let name = address.split(['/', ':']).next().unwrap_or_default();
        if name.is_empty() {
            return own;
        }
        let (scheme, host) = own.split_once("://").unwrap_or(("http", &own));
        let port = host.rsplit_once(':').map(|(_, port)| format!(":{port}"));
        format!("{scheme}://{name}{}", port.unwrap_or_default())
    }

    /// Makes the site and the templates the current ones of the thread.
    fn enter(&self, request: &RequestHandle) -> Outcome<Guard> {
        let host = self.host_url(request);
        let page = request
            .with(|request| arr::isset(request.query().all(), "page").map_or(1, ops::to_int));
        let site = self.site.clone().with_host_url(&host).with_page(page);
        let environment = templating::environment(&site, &self.services, &self.sources);
        templating::set(Some(environment?));
        Ok(site.enter())
    }

    /// Calls a function with the services and the site, for a command of the
    /// console.
    pub fn with_services<T>(&self, run: impl FnOnce(&Services) -> Outcome<T>) -> Outcome<T> {
        let guard = self.enter(&RequestHandle::new(Request::default()))?;
        let result = run(&self.services);
        templating::set(None);
        drop(guard);
        result
    }

    /// Calls a function with the Twig environment of a request that no
    /// controller answers, such as for the text of a mail.
    pub fn with_templates<T>(
        &self,
        request: &RequestHandle,
        run: impl FnOnce(&twig::Environment) -> T,
    ) -> Outcome<Option<T>> {
        let guard = self.enter(request)?;
        self.services.requests().push(request.clone());
        let result = templating::get().map(|environment| run(&environment));
        self.services.requests().pop();
        templating::set(None);
        drop(guard);
        Ok(result)
    }
}

impl RunnableKernel for Kernel {}

/// The options of `framework.session`.
fn session_options() -> PhpArray {
    let mut options = PhpArray::new();
    // The default values of FrameworkBundle.
    options.insert("cache_limiter", "0".into());
    options.insert("gc_probability", Value::Int(1));
    options.insert("cookie_lifetime", Value::Int(1_209_600));
    options.insert("cookie_secure", Value::Bool(true));
    options.insert("cookie_httponly", Value::Bool(true));
    options.insert("cookie_samesite", "lax".into());
    options
}
