//! The services of one request that templates and records use: the objects
//! that the container of PHP gives to the Twig extensions.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::{RequestHandle, RequestStack};
use symfony_translation_contracts::TranslatorInterface;

use crate::canonical::{Canonical, Link};
use crate::doctrine::Manager;
use crate::entity::Outcome;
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
        Self {
            shared,
            manager,
            requests,
            urls,
            canonical: Mutex::default(),
            widgets: Widgets::default(),
            printed: Mutex::default(),
        }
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

    /// All locales of the site.
    pub fn locales(&self) -> &[String] {
        &self.shared.locales
    }

    /// The folder of the public files.
    pub const fn public_folder(&self) -> &PathBuf {
        &self.shared.public_folder
    }

    /// The secret of the site.
    pub fn secret(&self) -> &str {
        &self.shared.secret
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
