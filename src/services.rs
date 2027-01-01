//! The services of one request that templates and records use: the objects
//! that the container of PHP gives to the Twig extensions.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use base64::Engine;
use base64::prelude::BASE64_STANDARD as STANDARD;
use php2rs_compatibility_tools::hash::{Output, hash};
use php2rs_compatibility_tools::value::random::random_bytes;
use php2rs_compatibility_tools::value::{Thrown, Value, php_array};
use symfony_cache::FilesystemAdapter;
use symfony_event_dispatcher::{ContractsEventDispatcherInterface, EventDispatcher, EventObject};
use symfony_form::exception::Error as FormError;
use symfony_form::form_factory_interface::FormFactoryRef;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::{RequestHandle, RequestStack};
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::http_kernel::{HttpKernelInterface, KernelRef};
use symfony_mime::Email;
use symfony_password_hasher::{
    HasherConfig, HasherSubject, PasswordHasherFactory, PasswordHasherFactoryInterface,
};
use symfony_security_core::authentication::token::storage::token_storage::TokenStorageInterface;
use symfony_security_core::authentication::token::storage::{
    TokenStorage, UsageTrackingTokenStorage,
};
use symfony_security_core::authorization::AuthorizationCheckerInterface;
use symfony_security_csrf::CsrfTokenManagerRef;
use symfony_security_csrf::csrf_token_manager::{CsrfTokenManager, Namespace};
use symfony_security_csrf::token_storage::SessionTokenStorage;
use symfony_security_http::http_utils::HttpUtils;
use symfony_security_http::logout::LogoutUrlGenerator;
use symfony_translation_contracts::TranslatorInterface;

use crate::canonical::{Canonical, Link};
use crate::configuration::Config;
use crate::doctrine::Manager;
use crate::encore::Encore;
use crate::entity::{Entity, Outcome, User};
use crate::extension::Extension;
use crate::routing::Urls;
use crate::security::logout::generator;
use crate::security::{Access, user_entity};
use crate::translations::files::Folder;
use crate::widget::Widgets;
use crate::{form, mailer};

/// The length of [`Services::nonce`] before its encoding.
const NONCE_BYTES: i64 = 16;

/// What a site gives to all its requests.
#[derive(Clone)]
pub struct Shared {
    /// The translator of the user interface.
    pub translator: Arc<dyn TranslatorInterface>,
    /// The files with the translations of the site.
    pub translations: Folder,
    /// `app_locales`: all locales of the site.
    pub locales: Vec<String>,
    /// The folder of the public files.
    pub public_folder: PathBuf,
    /// The folder of the caches, which "Clear the cache" removes.
    pub cache_folder: PathBuf,
    /// `bolt.backend_url`: the path of the control panel.
    pub backend_url: String,
    /// `APP_SECRET`.
    pub secret: String,
    /// `MAILER_DSN`: how mails are sent.
    pub mailer: String,
    /// The extensions of the site.
    pub extensions: Vec<Extension>,
    /// `bolt.remember_lifetime`: for how many seconds a browser can remember
    /// a user that signed in.
    pub remember_lifetime: i64,
    /// The configuration, which has the permissions.
    pub config: Arc<Config>,
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shared")
            .field("locales", &self.locales)
            .field("public_folder", &self.public_folder)
            .finish_non_exhaustive()
    }
}

/// The services of a request.
pub struct Services {
    shared: Shared,
    manager: Arc<Manager>,
    requests: RequestStack,
    urls: Urls,
    canonical: Mutex<Canonical>,
    widgets: Widgets,
    printed: Mutex<Vec<u8>>,
    kernel: OnceLock<Weak<dyn HttpKernelInterface>>,
    dispatcher: OnceLock<Weak<EventDispatcher>>,
    http_utils: OnceLock<Arc<HttpUtils>>,
    untracked: Arc<TokenStorage>,
    tokens: Arc<UsageTrackingTokenStorage>,
    access: Access,
    csrf: CsrfTokenManagerRef,
    csrf_storage: Arc<SessionTokenStorage>,
    forms: OnceLock<FormFactoryRef>,
    hashers: Arc<PasswordHasherFactory>,
    encore: Encore,
    nonce: OnceLock<String>,
    logout_urls: Arc<LogoutUrlGenerator>,
}

impl fmt::Debug for Services {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Services")
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

/// The makers of the hashes of passwords: `password_hashers` of
/// `config/packages/security.yaml`.
pub fn password_hashers() -> PasswordHasherFactory {
    let hasher = HasherConfig::options(php_array!["algorithm" => "auto"]);
    PasswordHasherFactory::new([(User::CLASS, hasher)])
}

impl Services {
    /// The services for the requests of a stack.
    pub fn new(shared: Shared, manager: Arc<Manager>, requests: RequestStack, urls: Urls) -> Self {
        let storage = Arc::new(TokenStorage::new());
        let untracked = Arc::clone(&storage);
        let tokens = Arc::new(UsageTrackingTokenStorage::new(storage, requests.clone()));
        let access = Access::new(&shared.config, tokens.clone());
        let csrf_storage = Arc::new(SessionTokenStorage::new(requests.clone(), None));
        let namespace = Namespace::RequestStack(requests.clone());
        let csrf = CsrfTokenManager::new(None, Some(csrf_storage.clone()), namespace);
        let logout_urls = generator(requests.clone(), urls.clone(), tokens.clone());
        Self {
            shared,
            manager,
            requests,
            urls,
            canonical: Mutex::default(),
            widgets: Widgets::default(),
            printed: Mutex::default(),
            kernel: OnceLock::new(),
            dispatcher: OnceLock::new(),
            http_utils: OnceLock::new(),
            untracked,
            tokens,
            access,
            csrf: Arc::new(csrf),
            csrf_storage,
            forms: OnceLock::new(),
            hashers: Arc::new(password_hashers()),
            encore: Encore::default(),
            nonce: OnceLock::new(),
            logout_urls: Arc::new(logout_urls),
        }
    }

    /// The kernel that handles the requests, to give it one more.
    pub fn kernel(&self) -> Option<KernelRef> {
        self.kernel.get().and_then(Weak::upgrade)
    }

    /// Sets the kernel, which owns these services.
    pub fn set_kernel(&self, kernel: &KernelRef) {
        // It is set one time, when the kernel is made.
        let _ = self.kernel.set(Arc::downgrade(kernel));
    }

    /// Sets the dispatcher of the kernel, whose listeners have these services.
    pub fn set_dispatcher(&self, dispatcher: &Arc<EventDispatcher>) {
        // It is set one time, when the kernel is made.
        let _ = self.dispatcher.set(Arc::downgrade(dispatcher));
    }

    /// `initialize()` of each extension.
    pub(crate) fn initialize_extensions(self: &Arc<Self>) -> Outcome<()> {
        let Some(dispatcher) = self.dispatcher.get().and_then(Weak::upgrade) else {
            return Ok(());
        };
        let mut all = self.extensions().iter();
        all.try_for_each(|extension| match extension.initialize {
            Some(initialize) => initialize(&dispatcher, self),
            None => Ok(()),
        })
    }

    /// `$dispatcher->dispatch()`: calls the listeners for an event.
    pub fn dispatch(&self, event: &mut dyn EventObject, name: &str) -> Result<(), Throwable> {
        match self.dispatcher.get().and_then(Weak::upgrade) {
            Some(dispatcher) => dispatcher.dispatch(event, Some(name)).map_err(Arc::from),
            None => Ok(()),
        }
    }

    /// `$mailer->send()`.
    pub fn send(&self, mail: Email) -> Result<(), Throwable> {
        let dispatcher = self.dispatcher.get().and_then(Weak::upgrade);
        mailer::send(&self.shared.mailer, dispatcher, mail)
    }

    /// `security.http_utils`: makes redirects that do not leave the site.
    pub fn http_utils(&self) -> Option<&Arc<HttpUtils>> {
        self.http_utils.get()
    }

    /// Sets the utilities, which the firewall uses too.
    pub fn set_http_utils(&self, utils: Arc<HttpUtils>) {
        // It is set one time, when the kernel is made.
        let _ = self.http_utils.set(utils);
    }

    /// Who is signed in.
    pub const fn tokens(&self) -> &Arc<UsageTrackingTokenStorage> {
        &self.tokens
    }

    /// The same, for the listener that reads the session.
    pub fn untracked_tokens(&self) -> Arc<TokenStorage> {
        Arc::clone(&self.untracked)
    }

    /// `getUser()`: the user of the site that is signed in.
    pub fn user(&self) -> Option<User> {
        let token = self.tokens.get_token().ok().flatten()?;
        user_entity(&token.get_user()?)
    }

    /// What each user can do.
    pub const fn access(&self) -> &Access {
        &self.access
    }

    /// `isGranted()`: whether the user can do something, with `subject` when
    /// the permission is for one record or content type.
    pub fn is_granted(&self, attribute: &str, subject: &Value) -> Outcome<bool> {
        let checker = &self.access.checker;
        let granted = checker.is_granted(&attribute.into(), subject, None);
        granted.map_err(|error| error.to_thrown())
    }

    /// The tokens that protect forms.
    pub const fn csrf(&self) -> &CsrfTokenManagerRef {
        &self.csrf
    }

    /// Where the session keeps those tokens.
    pub fn csrf_storage(&self) -> Arc<SessionTokenStorage> {
        Arc::clone(&self.csrf_storage)
    }

    /// The makers of the hashes of passwords.
    pub fn hashers(&self) -> Arc<PasswordHasherFactory> {
        Arc::clone(&self.hashers)
    }

    /// Gives a user another password.
    pub fn set_password(&self, user: &User, password: &str) -> Outcome<()> {
        let hash = self
            .hashers
            .get_password_hasher(HasherSubject::name(User::CLASS))
            .and_then(|hasher| hasher.hash(password, None))
            .map_err(|error| error.to_thrown())?;
        user.write("password", hash)
    }

    /// The factory of the forms.
    pub fn forms(&self) -> Result<&FormFactoryRef, FormError> {
        if let Some(forms) = self.forms.get() {
            return Ok(forms);
        }
        let forms = form::factory(self)?;
        Ok(self.forms.get_or_init(|| forms))
    }

    /// The scripts and styles of the control panel.
    pub const fn encore(&self) -> &Encore {
        &self.encore
    }

    /// The addresses that end a session.
    pub const fn logout_urls(&self) -> &Arc<LogoutUrlGenerator> {
        &self.logout_urls
    }

    /// `NonceGenerator`: the random text that names the scripts of this
    /// request in a content security policy.
    pub fn nonce(&self) -> Outcome<String> {
        if let Some(nonce) = self.nonce.get() {
            return Ok(nonce.clone());
        }
        let nonce = STANDARD.encode(random_bytes(NONCE_BYTES)?);
        Ok(self.nonce.get_or_init(|| nonce).clone())
    }

    /// `bolt.remember_lifetime`.
    pub const fn remember_lifetime(&self) -> i64 {
        self.shared.remember_lifetime
    }

    /// `APP_SECRET`.
    pub fn secret(&self) -> &str {
        &self.shared.secret
    }

    /// The requests that the kernel handles now.
    pub const fn requests(&self) -> &RequestStack {
        &self.requests
    }

    /// What the site gives to all its requests.
    pub const fn shared(&self) -> &Shared {
        &self.shared
    }

    /// The entity manager.
    pub const fn manager(&self) -> &Arc<Manager> {
        &self.manager
    }

    /// The addresses of the routes.
    pub const fn urls(&self) -> &Urls {
        &self.urls
    }

    /// The widgets of the page.
    pub const fn widgets(&self) -> &Widgets {
        &self.widgets
    }

    /// The files with the translations of the site.
    pub fn translations(&self) -> &Folder {
        &self.shared.translations
    }

    /// The translator of the user interface.
    pub fn translator(&self) -> &dyn TranslatorInterface {
        &*self.shared.translator
    }

    /// The same, to keep it.
    pub fn shared_translator(&self) -> Arc<dyn TranslatorInterface> {
        Arc::clone(&self.shared.translator)
    }

    /// All locales of the site.
    pub fn locales(&self) -> &[String] {
        &self.shared.locales
    }

    /// The folder of the public files.
    pub const fn public_folder(&self) -> &PathBuf {
        &self.shared.public_folder
    }

    /// The path of the control panel.
    pub fn backend_url(&self) -> &str {
        &self.shared.backend_url
    }

    /// `cache.app`: the cache of the program, in files.
    pub fn cache(&self) -> Outcome<FilesystemAdapter> {
        let folder = self.shared.cache_folder.join("pools/app");
        FilesystemAdapter::create(b"app", 0, Some(folder.to_string_lossy().as_bytes()), None)
            .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))
    }

    /// The folder of the caches.
    pub const fn cache_folder(&self) -> &PathBuf {
        &self.shared.cache_folder
    }

    /// `CommonExtension::generateSecret()`: the code in the address of the
    /// preview of a record.
    pub fn secret_for(&self, slug: &str) -> Outcome<String> {
        if self.shared.secret.is_empty() {
            return Err(Thrown::new("RuntimeException", "App secret not set", 0));
        }
        let text = format!("{}{slug}", self.shared.secret);
        let code = hash(b"md5", text.as_bytes(), Output::Hex)?;
        Ok(code.to_string_lossy().into_owned())
    }

    /// The extensions of the site.
    pub fn extensions(&self) -> &[Extension] {
        &self.shared.extensions
    }

    /// The current request, an empty one outside a request.
    pub fn request(&self) -> RequestHandle {
        self.requests
            .get_current_request()
            .unwrap_or_else(|| RequestHandle::new(Request::default()))
    }

    /// The locale of the current request.
    pub fn locale(&self) -> String {
        let locale = self.request().with(Request::get_locale);
        locale.to_string_lossy().into_owned()
    }

    /// The canonical address of the page, or of another route.
    pub fn canonical(&self, link: Option<Link>) -> Outcome<Option<String>> {
        let mut canonical = self.lock_canonical();
        canonical.get(&self.urls, &self.request(), link)
    }

    /// The path of the canonical address.
    pub fn canonical_path(&self) -> Outcome<Option<String>> {
        let mut canonical = self.lock_canonical();
        canonical.path_of(&self.urls, &self.request(), None)
    }

    /// Sets the canonical address of the page.
    pub fn set_canonical(&self, link: Link) -> Outcome<()> {
        let mut canonical = self.lock_canonical();
        canonical.set_link(&self.urls, &self.request(), link)
    }

    fn lock_canonical(&self) -> std::sync::MutexGuard<'_, Canonical> {
        self.canonical
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// `echo` in a Twig function: the text goes before the page, because
    /// the function does not have the output of the template.
    pub fn print(&self, text: &[u8]) {
        let mut printed = self.printed.lock().unwrap_or_else(PoisonError::into_inner);
        printed.extend_from_slice(text);
    }

    /// The texts of [`print`](Self::print), which are then removed.
    pub fn take_printed(&self) -> Vec<u8> {
        let mut printed = self.printed.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *printed)
    }
}
