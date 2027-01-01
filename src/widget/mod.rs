//! Port of `src/Widgets.php` and `src/Widget`: parts of a page that an
//! extension adds, at a place in a template or in the finished HTML.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_cache_contracts::CacheInterface;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use twig::Environment;

use crate::controller::throwable;
use crate::entity::Outcome;
use crate::site;
use crate::support::arr;
use crate::support::str::slug;

mod bolt;
mod injector;

pub use bolt::{Canonical, Header, MaintenanceMode, Snippet, render};
pub use injector::Target;

/// The name of the attribute with the zone of a request.
pub(crate) const ZONE: &str = "zone";

/// `RequestZone`: the part of the site that a request is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The public pages.
    Frontend,
    /// The control panel.
    Backend,
    /// The requests of scripts.
    Async,
    /// The pages for errors.
    Error,
    /// All of these.
    Everywhere,
    /// None of these.
    Nowhere,
}

impl Zone {
    /// The name in the attribute `zone` of a request.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Frontend => "frontend",
            Self::Backend => "backend",
            Self::Async => "async",
            Self::Error => "error",
            Self::Everywhere => "everywhere",
            Self::Nowhere => "nowhere",
        }
    }

    /// `getFromRequest()`.
    pub fn of_request(request: &RequestHandle) -> Self {
        let name = request.with(|request| request.attributes().get(ZONE, Value::Null));
        Self::of_name(&arr::text(&name))
    }

    /// The zone with this name, [`Nowhere`](Self::Nowhere) for another name.
    pub fn of_name(name: &str) -> Self {
        [
            Self::Frontend,
            Self::Backend,
            Self::Async,
            Self::Error,
            Self::Everywhere,
        ]
        .into_iter()
        .find(|zone| zone.name() == name)
        .unwrap_or(Self::Nowhere)
    }
}

/// `WidgetInterface`.
pub trait Widget: Send + Sync {
    /// The name, which no other widget has.
    fn name(&self) -> &str;

    /// Where the widget goes in the finished HTML, or the names of places in
    /// templates.
    fn targets(&self) -> Vec<Target>;

    /// The part of the site that shows the widget.
    fn zone(&self) -> Zone {
        Zone::Frontend
    }

    /// The order in one place, the lowest number first.
    fn priority(&self) -> i64 {
        0
    }

    /// `CacheTrait`: for how many seconds the HTML stays in the cache, `None`
    /// for a widget that is not in the cache.
    fn lifetime(&self) -> Option<i64> {
        None
    }

    /// The HTML, `None` for a widget that writes nothing.
    fn render(&self, twig: &Environment, parameters: &PhpArray) -> Outcome<Option<String>>;

    /// Changes the response, such as its headers.
    fn change_response(&self, _response: &mut Response) -> Outcome<()> {
        Ok(())
    }
}

/// The widgets of a page.
#[derive(Default)]
pub struct Widgets {
    queue: Mutex<Vec<Arc<dyn Widget>>>,
    /// The HTML of the widgets that were shown, by their names.
    rendered: Mutex<Vec<(String, String)>>,
}

impl fmt::Debug for Widgets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.queue().iter().map(|w| w.name().to_owned()).collect();
        f.debug_struct("Widgets")
            .field("queue", &names)
            .finish_non_exhaustive()
    }
}

impl Widgets {
    fn queue(&self) -> Vec<Arc<dyn Widget>> {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// `registerWidget()`.
    pub fn register(&self, widget: Arc<dyn Widget>) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(widget);
    }

    /// `listWidgetsForTarget()`.
    pub fn for_target(&self, target: &str) -> Vec<Arc<dyn Widget>> {
        let mut widgets = self.queue();
        widgets.retain(|widget| widget.targets().iter().any(|held| held.name() == target));
        widgets.sort_by_key(|widget| widget.priority());
        widgets
    }

    /// `renderWidgetsForTarget()`.
    pub fn render_target(
        &self,
        twig: &Environment,
        target: &str,
        parameters: &PhpArray,
    ) -> Outcome<String> {
        self.for_target(target)
            .iter()
            .map(|widget| self.invoke(twig, &**widget, parameters))
            .collect()
    }

    /// `renderWidgetByName()`.
    pub fn render_name(
        &self,
        twig: &Environment,
        name: &str,
        parameters: &PhpArray,
    ) -> Outcome<String> {
        match self.queue().iter().find(|widget| widget.name() == name) {
            Some(widget) => self.invoke(twig, &**widget, parameters),
            None => Ok(String::new()),
        }
    }

    /// `invokeWidget()`: a widget is rendered one time for each page.
    fn invoke(
        &self,
        twig: &Environment,
        widget: &dyn Widget,
        parameters: &PhpArray,
    ) -> Outcome<String> {
        let rendered = || self.rendered.lock().unwrap_or_else(PoisonError::into_inner);
        let held = rendered()
            .iter()
            .find(|(name, _)| name == widget.name())
            .map(|(_, html)| html.clone());
        if let Some(html) = held {
            return Ok(html);
        }
        let html = match widget.lifetime() {
            Some(lifetime) => cached(widget, lifetime, || widget.render(twig, parameters))?,
            None => widget.render(twig, parameters)?,
        };
        if let Some(html) = &html {
            rendered().push((widget.name().to_owned(), html.clone()));
        }
        Ok(html.unwrap_or_default())
    }

    /// `processQueue()`: adds the widgets of a zone to a finished response.
    pub fn process(&self, twig: &Environment, zone: Zone, response: &mut Response) -> Outcome<()> {
        if zone == Zone::Nowhere {
            return Ok(());
        }
        for widget in self.queue() {
            if widget.zone() == zone || widget.zone() == Zone::Everywhere {
                injector::inject(twig, &*widget, response)?;
            }
        }
        Ok(())
    }
}

/// `CacheTrait::__invoke()`: the HTML in the cache, which `render` makes when
/// there is none.
fn cached(
    widget: &dyn Widget,
    lifetime: i64,
    render: impl Fn() -> Outcome<Option<String>>,
) -> Outcome<Option<String>> {
    let key = format!(
        "{}-{}-{lifetime}",
        slug(widget.name()),
        widget.zone().name()
    );
    let pool = site::current()?.services()?.cache()?;
    let html = pool.get(
        key.as_bytes(),
        &mut |item, _| {
            item.expires_after_value(&lifetime.into())?;
            let html = render().map_err(throwable)?;
            Ok(html.map_or(Value::Null, Value::from))
        },
        None,
        &mut PhpArray::new(),
    );
    let html = html.map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
    Ok((!html.is_null()).then(|| arr::text(&html)))
}

/// The HTML of a widget with the element that `BaseWidget::run()` puts around
/// it.
pub fn boxed(name: &str, html: &str) -> String {
    let id = slug(name);
    format!("<div class=\"widget\" id=\"widget-{id}\" name=\"{name}\">{html}</div>")
}

/// The error of a response as a PHP exception.
pub(crate) fn thrown(error: &symfony_http_foundation::exception::Error) -> Thrown {
    Thrown::new(error.class().name(), error.message().clone(), 0)
}
