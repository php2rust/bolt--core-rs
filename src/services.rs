//! The services of one request that templates and records use: the objects
//! that the container of PHP gives to the Twig extensions.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use php2rs_compatibility_tools::hash::{Output, hash};
use php2rs_compatibility_tools::value::Thrown;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::{RequestHandle, RequestStack};
use symfony_http_kernel::http_kernel::{HttpKernelInterface, KernelRef};
use symfony_security_core::authentication::token::storage::{
    TokenStorage, UsageTrackingTokenStorage,
};
use symfony_translation_contracts::TranslatorInterface;

use crate::canonical::{Canonical, Link};
use crate::doctrine::Manager;
use crate::entity::Outcome;
use crate::extension::Extension;
use crate::routing::Urls;
use crate::widget::Widgets;

/// What a site gives to all its requests.
#[derive(Clone)]
pub struct Shared {
    /// The translator of the user interface.
    pub translator: Arc<dyn TranslatorInterface>,
    /// `app_locales`: all locales of the site.
    pub locales: Vec<String>,
    /// The folder of the public files.
    pub public_folder: PathBuf,
    /// `APP_SECRET`.
    pub secret: String,
    /// The extensions of the site.
    pub extensions: Vec<Extension>,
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
    tokens: Arc<UsageTrackingTokenStorage>,
}

impl fmt::Debug for Services {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Services")
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

impl Services {
    /// The services for the requests of a stack.
    pub fn new(shared: Shared, manager: Arc<Manager>, requests: RequestStack, urls: Urls) -> Self {
        let storage = Arc::new(TokenStorage::new());
        let tokens = Arc::new(UsageTrackingTokenStorage::new(storage, requests.clone()));
        Self {
            shared,
            manager,
            requests,
            urls,
            canonical: Mutex::default(),
            widgets: Widgets::default(),
            printed: Mutex::default(),
            kernel: OnceLock::new(),
            tokens,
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

    /// Who is signed in.
    pub const fn tokens(&self) -> &Arc<UsageTrackingTokenStorage> {
        &self.tokens
    }

    /// The requests that the kernel handles now.
    pub const fn requests(&self) -> &RequestStack {
        &self.requests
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
