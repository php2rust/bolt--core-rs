//! What PHP keeps in static properties and services for one request: the
//! configuration, the locale and the address of the site. An entity has no
//! other way to reach them.

use std::cell::RefCell;
use std::fmt;
use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value};

use crate::configuration::Config;
use crate::entity::Outcome;
use crate::error::FieldError;
use crate::sanitiser::Sanitiser;
use crate::services::Services;
use crate::support::arr;

/// Renders a text with Twig code, with a record as the variable `record`.
pub type TextRenderer = Arc<dyn Fn(&str, &Value) -> Outcome<String> + Send + Sync>;

/// The site that this thread works on.
#[derive(Clone)]
pub struct Site {
    config: Arc<Config>,
    sanitiser: Arc<Sanitiser>,
    locale: Option<String>,
    default_locale: String,
    host_url: String,
    page: i64,
    renderer: Option<TextRenderer>,
    services: Option<Arc<Services>>,
}

impl fmt::Debug for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Site")
            .field("default_locale", &self.default_locale)
            .field("host_url", &self.host_url)
            .finish_non_exhaustive()
    }
}

impl Site {
    /// A site with this configuration, default locale and address, such as
    /// `https://example.org`.
    pub fn new(config: Arc<Config>, default_locale: &str, host_url: &str) -> Self {
        Self {
            sanitiser: Arc::new(Sanitiser::new(&config)),
            config,
            locale: None,
            default_locale: default_locale.to_owned(),
            host_url: host_url.to_owned(),
            page: 1,
            renderer: None,
            services: None,
        }
    }

    /// Sets the locale of the request.
    #[must_use]
    pub fn with_locale(mut self, locale: &str) -> Self {
        self.locale = Some(locale.to_owned());
        self
    }

    /// Sets the address, when the request gives it.
    #[must_use]
    pub fn with_host_url(mut self, host_url: &str) -> Self {
        host_url.clone_into(&mut self.host_url);
        self
    }

    /// Sets the number of the page that the request asks for.
    #[must_use]
    pub const fn with_page(mut self, page: i64) -> Self {
        self.page = page;
        self
    }

    /// Adds the renderer for the fields with `allow_twig`.
    #[must_use]
    pub fn with_renderer(mut self, renderer: TextRenderer) -> Self {
        self.renderer = Some(renderer);
        self
    }

    /// Adds the services of a request.
    #[must_use]
    pub fn with_services(mut self, services: Arc<Services>) -> Self {
        self.services = Some(services);
        self
    }

    /// Makes this the current site of the thread until the guard is dropped.
    pub fn enter(self) -> Guard {
        let previous = CURRENT.with(|current| current.replace(Some(Arc::new(self))));
        Guard { previous }
    }

    /// The configuration.
    pub const fn config(&self) -> &Arc<Config> {
        &self.config
    }

    /// The definitions in a part of the configuration, such as `contenttypes`.
    pub fn section(&self, name: &str) -> PhpArray {
        self.config.get(name).as_ref().map_or_default(arr::cast)
    }

    /// The locale of the request, `None` outside a request.
    pub fn locale(&self) -> Option<&str> {
        self.locale.as_deref()
    }

    /// The locale of the site.
    pub fn default_locale(&self) -> &str {
        &self.default_locale
    }

    /// The number of the page in a list that the request asks for.
    pub const fn page(&self) -> i64 {
        self.page
    }

    /// The address without a path.
    pub fn host_url(&self) -> &str {
        &self.host_url
    }

    /// The services of the request.
    pub fn services(&self) -> Outcome<Arc<Services>> {
        Ok(self.services.clone().ok_or(FieldError::NoRequest)?)
    }

    /// `Sanitiser::clean()`.
    pub fn sanitise(&self, html: &str) -> String {
        self.sanitiser.clean(html)
    }

    /// Renders the Twig code in the value of a field, `None` when the site
    /// has no renderer.
    pub fn render_text(&self, text: &str, record: &Value) -> Outcome<Option<String>> {
        let render = self.renderer.as_ref();
        render.map(|render| render(text, record)).transpose()
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Site>>> = const { RefCell::new(None) };
}

/// Sets the previous site back.
#[derive(Debug)]
#[must_use = "the site is current only as long as the guard is there"]
pub struct Guard {
    previous: Option<Arc<Site>>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CURRENT.with(|current| current.replace(previous));
    }
}

/// The current site.
pub fn current() -> Outcome<Arc<Site>> {
    let site = CURRENT.with(|current| current.borrow().clone());
    Ok(site.ok_or(FieldError::NoSite)?)
}

/// Sets the locale of the request in the current site.
pub fn set_locale(locale: &str) -> Outcome<()> {
    let site = Site::clone(&*current()?).with_locale(locale);
    CURRENT.with(|current| current.replace(Some(Arc::new(site))));
    Ok(())
}
